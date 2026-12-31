mod glass;
mod tabs;
mod text;

pub use self::glass::decode_favicon_pixmap;
pub use self::tabs::tab_group_palette;
pub(crate) use self::glass::{
    build_rounded_rect_path, copy_rgba_to_bgra, draw_rounded_rect, fill_rect, intersect_rect,
    to_skia_color,
};
use self::glass::*;
use self::tabs::*;
use self::text::*;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;


use crate::session::{
    NavHistory, SplitPane, TabGroup, TabId, TabLifecycleState, TabState, Workspace, WorkspaceId,
};
use crate::theme::{Color, ThemeTokens};
use crate::url_input::extract_domain;
use crate::ui::anim::ChromeMotionSnapshot;
use crate::ui::icons::{IconCache, IconId};
use crate::ui::layout::{
    scale_px, ChromeLayout, HitTarget, Rect,
};
use crate::ui::BookmarkBarSlot;

pub const URL_PLACEHOLDER_DISPLAY: &str = "Arama yap veya adres yaz...";

pub(super) const WIN_CLOSE_HOVER_RED: Color = Color::hex(0xEF4444);
pub(super) const WIN_CLOSE_HOVER_FG: Color = Color::hex(0xFFFFFF);
pub(super) const PRIVATE_BADGE_BG: Color = Color::rgba(0x8B, 0x5C, 0xF6, 0x26);
pub(super) const PRIVATE_BADGE_BORDER: Color = Color::rgba(0x8B, 0x5C, 0xF6, 0x80);
pub(super) const PRIVATE_BAR_ACCENT: Color = Color::rgba(0x8B, 0x5C, 0xF6, 0xC8);
pub(super) const PRIVATE_BAR_WASH: Color = Color::rgba(0x8B, 0x5C, 0xF6, 0x14);
pub(super) const SLEEP_OPACITY: f32 = 0.50;
pub(super) const ROUNDED_CORNER_KAPPA: f32 = 0.552_284_8;
pub(super) const MAX_TEXT_CACHE_ENTRIES: usize = 384;
pub(super) const MAX_TEXT_CACHE_STRING_BYTES: usize = 256;
pub(super) const MAX_TEXT_CACHE_PIXELS: usize = 2048 * 128;

/// Canonical pixel slot size for tab favicons in both Left Rail and Top Tabs.
pub fn tab_favicon_slot_px(dpi_scale: f32) -> u32 {
    scale_px(16, dpi_scale).max(12) as u32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextAlign {
    Left,
    Center,
    Right,
}

pub struct ChromeRenderState<'a> {
    pub theme: &'a ThemeTokens,
    pub layout: &'a ChromeLayout,
    pub dpi_scale: f32,
    pub tabs: &'a [TabState],
    pub tab_groups: &'a [TabGroup],
    pub workspaces: &'a [Workspace],
    pub active_workspace_id: WorkspaceId,
    pub audio_workspace_ids: &'a [WorkspaceId],
    pub active_tab_id: TabId,
    pub dragging_tab_id: Option<TabId>,
    pub drag_insert_slot: Option<usize>,
    pub drag_hover_workspace: Option<WorkspaceId>,
    pub tab_drag_hover_bookmarks_bar: bool,
    pub tab_drag_hover_bookmark_folder: Option<usize>,
    pub drag_detach_ready: bool,
    pub drag_merge_ready: bool,
    pub external_tab_drop_target: bool,
    pub tab_favicons: &'a HashMap<TabId, tiny_skia::Pixmap>,
    pub bookmark_bar_entries: &'a [BookmarkBarSlot],
    pub bookmark_drag_source_idx: Option<usize>,
    pub bookmark_drag_insert_x: Option<i32>,
    pub bookmark_drag_hover_folder: Option<usize>,
    pub domain_favicons: &'a HashMap<String, Option<tiny_skia::Pixmap>>,
    pub split_focused_pane: Option<SplitPane>,
    pub url_display: &'a str,
    pub url_edit_active: bool,
    pub is_https: bool,
    pub is_bookmarked: bool,
    pub is_reader_mode: bool,
    pub media_hub_playing_count: usize,
    pub shield_count: u32,
    pub password_match_count: usize,
    pub adblock_paused_on_site: bool,
    pub adblock_enabled: bool,
    pub ram_mb: u64,
    pub hovered_target: HitTarget,
    pub sidebar_expanded: bool,
    pub is_private: bool,
    pub motion: ChromeMotionSnapshot,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub is_loading: bool,
    pub loading_progress: f32,
    pub loading_bar_alpha: f32,
    pub tls_error: bool,
    pub is_insecure_http: bool,
    pub is_maximized: bool,
    pub status_text: &'a str,
    pub zoom_percent: u16,
    pub default_zoom_percent: u16,
    pub active_downloads_count: usize,
    pub download_progress_pct: Option<u8>,
    pub downloads_indeterminate: bool,
    pub downloads_completed_dot: bool,
    pub downloads_anim_phase: f32,
    pub game_flow_mode: bool,
    pub split_titles: Option<(&'a str, &'a str)>,
    pub tab_scroll_offset: i32,
    pub transparent_glass_backdrop: bool,
}

pub(super) fn sample_tabs() -> &'static [TabState] {
    static TABS: OnceLock<Vec<TabState>> = OnceLock::new();
    TABS.get_or_init(|| {
        vec![
            TabState {
                id: 1,
                url: "https://example.com/istanbul".to_string(),
                title: "Şekerleme Tarifi — İstanbul".to_string(),
                history: NavHistory::new("https://example.com/istanbul"),
                pinned: false,
                playing_audio: false,
                active_download: false,
                blocked_count: 14,
                scroll_y: 0.0,
                zoom_factor: 1.0,
                preview_path: None,
                favicon_path: None,
                muted: false,
                is_loading: false,
                tls_valid: None,
                crashed: false,
                form_dirty: false,
                lifecycle: TabLifecycleState::Active,
                last_active_epoch_ms: 1000,
                group_id: None,
            },
            TabState {
                id: 2,
                url: "https://doc.rust-lang.org/book/".to_string(),
                title: "The Rust Programming Language".to_string(),
                history: NavHistory::new("https://doc.rust-lang.org/book/"),
                pinned: true,
                playing_audio: true,
                active_download: false,
                blocked_count: 3,
                scroll_y: 0.0,
                zoom_factor: 1.0,
                preview_path: None,
                favicon_path: None,
                muted: false,
                is_loading: false,
                tls_valid: None,
                crashed: false,
                form_dirty: false,
                lifecycle: TabLifecycleState::BackgroundLive,
                last_active_epoch_ms: 900,
                group_id: None,
            },
            TabState {
                id: 3,
                url: "https://news.ycombinator.com/".to_string(),
                title: "Uyuyan Sekme — Arşiv".to_string(),
                history: NavHistory::new("https://news.ycombinator.com/"),
                pinned: false,
                playing_audio: false,
                active_download: false,
                blocked_count: 0,
                scroll_y: 0.0,
                zoom_factor: 1.0,
                preview_path: None,
                favicon_path: None,
                muted: false,
                is_loading: false,
                tls_valid: None,
                crashed: false,
                form_dirty: false,
                lifecycle: TabLifecycleState::Sleeping,
                last_active_epoch_ms: 100,
                group_id: None,
            },
        ]
    })
}

pub(super) fn sample_workspaces() -> &'static [Workspace] {
    static WORKSPACES: OnceLock<Vec<Workspace>> = OnceLock::new();
    WORKSPACES.get_or_init(|| {
        vec![
            Workspace {
                id: 1,
                name: "Genel".to_string(),
                badge: "GN".to_string(),
                tabs: Vec::new(),
                active_tab: 1,
                split: None,
                groups: Vec::new(),
            },
            Workspace {
                id: 2,
                name: "Video / Flow".to_string(),
                badge: "VF".to_string(),
                tabs: Vec::new(),
                active_tab: 2,
                split: None,
                groups: Vec::new(),
            },
            Workspace {
                id: 3,
                name: "Oyun".to_string(),
                badge: "OY".to_string(),
                tabs: Vec::new(),
                active_tab: 3,
                split: None,
                groups: Vec::new(),
            },
        ]
    })
}

pub(super) fn empty_favicons() -> &'static HashMap<TabId, tiny_skia::Pixmap> {
    static EMPTY: OnceLock<HashMap<TabId, tiny_skia::Pixmap>> = OnceLock::new();
    EMPTY.get_or_init(HashMap::new)
}

pub(super) fn empty_domain_favicons() -> &'static HashMap<String, Option<tiny_skia::Pixmap>> {
    static EMPTY: OnceLock<HashMap<String, Option<tiny_skia::Pixmap>>> = OnceLock::new();
    EMPTY.get_or_init(HashMap::new)
}

pub struct ChromeRenderer {
    pub(super) pixmap: Option<tiny_skia::Pixmap>,
    pub(super) bgra_buf: Vec<u8>,
    pub(super) icons: IconCache,
    text: Rc<RefCell<TextPainter>>,
}

impl Default for ChromeRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl ChromeRenderer {
    pub fn new() -> Self {
        Self {
            pixmap: None,
            bgra_buf: Vec::new(),
            icons: IconCache::new(),
            text: TextPainter::shared_ui_thread(),
        }
    }

    /// Renders the full browser chrome into a persistent top-down Win32 BGRA (`[B, G, R, A]`) buffer.
    ///
    /// Returns `&[]` safely when `width == 0 || height == 0`.
    pub fn render_to_bgra(
        &mut self,
        width: u32,
        height: u32,
        state: &ChromeRenderState<'_>,
    ) -> &[u8] {
        self.render_dirty_to_bgra(
            width,
            height,
            state,
            Rect::new(0, 0, width as i32, height as i32),
        )
    }

    /// Renders only the chrome strips intersecting `dirty_rect` and swizzles only `dirty_rect`
    /// into the persistent BGRA buffer, skipping the large WebView2-occluded interior when
    /// `dirty_rect` lies strictly within `top_tab_strip` / `top_bar` / `left_rail`.
    pub fn render_dirty_to_bgra(
        &mut self,
        width: u32,
        height: u32,
        state: &ChromeRenderState<'_>,
        dirty_rect: Rect,
    ) -> &[u8] {
        if width == 0 || height == 0 {
            return &[];
        }
        let Some(byte_len) = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(4))
        else {
            return &[];
        };

        let needs_realloc = self
            .pixmap
            .as_ref()
            .is_none_or(|pm| pm.width() != width || pm.height() != height)
            || self.bgra_buf.len() != byte_len;
        if needs_realloc {
            let Some(new_pm) = tiny_skia::Pixmap::new(width, height) else {
                return &[];
            };
            self.pixmap = Some(new_pm);
            self.bgra_buf.resize(byte_len, 0);
        }

        let full_rect = Rect::new(0, 0, width as i32, height as i32);
        let eff_dirty = if needs_realloc {
            full_rect
        } else {
            intersect_rect(dirty_rect, full_rect)
        };
        if eff_dirty.is_empty() {
            return &self.bgra_buf;
        }
        let full_paint = needs_realloc || eff_dirty == full_rect;

        let Some(pixmap) = self.pixmap.as_mut() else {
            return &[];
        };
        let mut pm = pixmap.as_mut();
        let theme = state.theme;
        let layout = state.layout;
        let dpi = if state.dpi_scale.is_finite() {
            state.dpi_scale.clamp(1.0, 4.0)
        } else {
            1.0
        };

        // Mica Backdrop Contrast Invariant: paint opaque theme.bg across the entire frame
        // unless genuine Windows 11 DWM glass translucency is explicitly enabled.
        let fallback_backdrop = if theme.is_dark {
            Color::hex(0x000000)
        } else {
            Color::hex(0xFFFFFF)
        };
        let base_bg = theme.bg.opaque_over(fallback_backdrop);
        let use_transparent_glass = state.transparent_glass_backdrop && theme.uses_mica;
        let glass_alpha: u8 = if use_transparent_glass {
            if theme.is_dark { 188 } else { 216 }
        } else {
            0xFF
        };
        let clear_raw = if use_transparent_glass {
            [0, 0, 0, 0]
        } else {
            to_premul_rgba(base_bg)
        };

        let surface_eff = theme.surface.opaque_over(base_bg);
        let border_eff = theme.border.opaque_over(surface_eff);
        let hover_eff = theme.hover.opaque_over(surface_eff);
        let tab_active_eff = theme.tab_active.opaque_over(surface_eff);
        let accent_soft_eff = theme.accent_soft.opaque_over(surface_eff);
        let accent_border_eff = theme.accent_border.opaque_over(surface_eff);
        let input_bg_eff = theme.input_bg.opaque_over(base_bg);
        let (bar_top_opaque, bar_bot_opaque, rail_top_opaque, rail_bot_opaque) =
            compute_chrome_surfaces(theme, base_bg, surface_eff);
        let with_glass_a = |c: Color| Color::rgba(c.r, c.g, c.b, glass_alpha);
        let bar_bg_top = with_glass_a(bar_top_opaque);
        let bar_bg_bot = with_glass_a(bar_bot_opaque);
        let rail_bg_top = with_glass_a(rail_top_opaque);
        let rail_bg_bot = with_glass_a(rail_bot_opaque);

        let palette = ChromePalette {
            base_bg,
            surface_eff,
            border_eff,
            hover_eff,
            tab_active_eff,
            accent_soft_eff,
            accent_border_eff,
            input_bg_eff,
            bar_bg_top,
            bar_bg_bot,
            rail_bg_top,
            rail_bg_bot,
            specular_top: theme.specular_top(),
            ambient_glow: theme.ambient_glow(),
            secondary_glow: theme.secondary_glow(),
            is_glass: theme.uses_mica,
            is_swiss: theme.is_swiss(),
            use_transparent_glass,
            glass_alpha,
            is_dark: theme.is_dark,
            accent: theme.accent,
            accent_fg: theme.accent_fg(),
        };

        let draw_canvas = full_paint
            || (!layout.canvas_outer.is_empty()
                && !intersect_rect(eff_dirty, layout.canvas_outer).is_empty());
        let draw_top_strip = layout.is_top_tabs
            && !layout.top_tab_strip.is_empty()
            && (full_paint || !intersect_rect(eff_dirty, layout.top_tab_strip).is_empty());
        let draw_bar = !layout.top_bar.is_empty()
            && (full_paint || !intersect_rect(eff_dirty, layout.top_bar).is_empty());
        let draw_bookmarks = !layout.bookmarks_bar.is_empty()
            && (full_paint || !intersect_rect(eff_dirty, layout.bookmarks_bar).is_empty());
        let draw_rail = !layout.left_rail.is_empty()
            && (full_paint || !intersect_rect(eff_dirty, layout.left_rail).is_empty());

        if full_paint {
            if use_transparent_glass {
                pm.fill(tiny_skia::Color::TRANSPARENT);
            } else {
                pm.fill(to_skia_color(base_bg));
            }
        } else {
            if draw_canvas {
                clear_rect_raw(&mut pm, layout.canvas_outer, clear_raw);
            }
            if draw_top_strip {
                clear_rect_raw(&mut pm, layout.top_tab_strip, clear_raw);
            }
            if draw_bar {
                clear_rect_raw(&mut pm, layout.top_bar, clear_raw);
            }
            if draw_bookmarks {
                clear_rect_raw(&mut pm, layout.bookmarks_bar, clear_raw);
            }
            if draw_rail {
                clear_rect_raw(&mut pm, layout.left_rail, clear_raw);
            }
        }

        let mut text_guard = self.text.borrow_mut();

        if draw_canvas {
            draw_canvas_frame(
                &mut pm,
                state,
                &palette,
                dpi,
                &mut self.icons,
                &mut text_guard,
            );
        }
        if draw_top_strip {
            draw_top_tab_strip(
                &mut pm,
                state,
                &palette,
                dpi,
                &mut self.icons,
                &mut text_guard,
            );
        }
        if draw_bar {
            draw_top_bar(
                &mut pm,
                state,
                &palette,
                dpi,
                &mut self.icons,
                &mut text_guard,
            );
        }
        if draw_bookmarks {
            draw_bookmarks_bar(
                &mut pm,
                state,
                &palette,
                dpi,
                &mut self.icons,
                &mut text_guard,
            );
        }
        if draw_rail {
            draw_left_rail(
                &mut pm,
                state,
                &palette,
                dpi,
                &mut self.icons,
                &mut text_guard,
            );
        }

        drop(text_guard);

        if full_paint {
            copy_rgba_to_bgra(pixmap.data(), &mut self.bgra_buf);
        } else {
            copy_rgba_to_bgra_rect(pixmap.data(), &mut self.bgra_buf, width as usize, eff_dirty);
        }
        &self.bgra_buf
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_text_line(
        &mut self,
        pixmap: &mut tiny_skia::PixmapMut<'_>,
        text: &str,
        rect: Rect,
        font_size_px: f32,
        color: Color,
        monospace: bool,
        bold: bool,
        align: TextAlign,
        clip: Rect,
    ) {
        self.text.borrow_mut().draw_line(
            pixmap,
            text,
            rect,
            font_size_px,
            color,
            monospace,
            bold,
            align,
            clip,
        );
    }

    pub(crate) fn measure_wrapped_text_height(
        &mut self,
        text: &str,
        max_width: i32,
        font_size_px: f32,
        bold: bool,
        line_height_mult: f32,
    ) -> i32 {
        self.text.borrow_mut().measure_wrapped_height(
            text,
            max_width,
            font_size_px,
            bold,
            line_height_mult,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_wrapped_text(
        &mut self,
        pixmap: &mut tiny_skia::PixmapMut<'_>,
        text: &str,
        rect: Rect,
        scroll_y: i32,
        font_size_px: f32,
        color: Color,
        bold: bool,
        line_height_mult: f32,
        clip: Rect,
    ) {
        self.text.borrow_mut().draw_wrapped(
            pixmap,
            text,
            rect,
            scroll_y,
            font_size_px,
            color,
            bold,
            line_height_mult,
            clip,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_icon(
        &mut self,
        pm: &mut tiny_skia::PixmapMut<'_>,
        id: IconId,
        size_px: u32,
        tint: Color,
        dst_x: i32,
        dst_y: i32,
        clip: Rect,
        opacity: f32,
    ) {
        draw_icon(pm, &mut self.icons, id, size_px, tint, dst_x, dst_y, clip, opacity);
    }
}

pub(super) struct ChromePalette {
    pub(super) base_bg: Color,
    pub(super) surface_eff: Color,
    pub(super) border_eff: Color,
    pub(super) hover_eff: Color,
    pub(super) tab_active_eff: Color,
    pub(super) accent_soft_eff: Color,
    pub(super) accent_border_eff: Color,
    pub(super) input_bg_eff: Color,
    pub(super) bar_bg_top: Color,
    pub(super) bar_bg_bot: Color,
    pub(super) rail_bg_top: Color,
    pub(super) rail_bg_bot: Color,
    pub(super) specular_top: Color,
    pub(super) ambient_glow: Color,
    pub(super) secondary_glow: Color,
    pub(super) is_glass: bool,
    pub(super) is_swiss: bool,
    pub(super) use_transparent_glass: bool,
    pub(super) glass_alpha: u8,
    pub(super) is_dark: bool,
    pub(super) accent: Color,
    pub(super) accent_fg: Color,
}

pub(super) fn compute_chrome_surfaces(
    theme: &ThemeTokens,
    base_bg: Color,
    surface_eff: Color,
) -> (Color, Color, Color, Color) {
    use crate::theme::ThemeId;
    if !theme.uses_mica {
        return (surface_eff, surface_eff, base_bg, base_bg);
    }
    let (bar_base, rail_base) = match theme.id {
        ThemeId::SunsetGlass => (
            Color::rgba(36, 17, 27, 224).opaque_over(base_bg),
            Color::rgba(28, 13, 21, 232).opaque_over(base_bg),
        ),
        ThemeId::DawnApricotGlass => (
            Color::rgba(255, 248, 240, 228).opaque_over(base_bg),
            Color::rgba(255, 243, 232, 235).opaque_over(base_bg),
        ),
        ThemeId::VelvetEspressoGlass => (
            Color::rgba(30, 18, 14, 228).opaque_over(base_bg),
            Color::rgba(24, 14, 11, 235).opaque_over(base_bg),
        ),
        ThemeId::DuskSplitGlass => (
            Color::rgba(30, 18, 40, 226).opaque_over(base_bg),
            Color::rgba(23, 14, 31, 234).opaque_over(base_bg),
        ),
        _ => (
            surface_eff,
            mix_color(base_bg, surface_eff, 0.85),
        ),
    };
    let white = Color::hex(0xFFFFFF);
    let black = Color::hex(0x000000);
    if theme.is_dark {
        (
            mix_color(bar_base, white, 0.055),
            mix_color(bar_base, black, 0.14),
            mix_color(rail_base, white, 0.045),
            mix_color(rail_base, black, 0.16),
        )
    } else {
        (
            mix_color(bar_base, white, 0.25),
            mix_color(bar_base, black, 0.04),
            mix_color(rail_base, white, 0.20),
            mix_color(rail_base, black, 0.05),
        )
    }
}


fn draw_canvas_frame(
    pm: &mut tiny_skia::PixmapMut<'_>,
    state: &ChromeRenderState<'_>,
    pal: &ChromePalette,
    dpi: f32,
    icons: &mut IconCache,
    text: &mut TextPainter,
) {
    let layout = state.layout;
    let theme = state.theme;
    let in_chrome = !layout.top_bar.is_empty()
        || !layout.left_rail.is_empty()
        || !layout.top_tab_strip.is_empty();

    if in_chrome && !layout.canvas_outer.is_empty() {
        let gutter_fill = if pal.use_transparent_glass {
            Color::rgba(
                pal.surface_eff.r,
                pal.surface_eff.g,
                pal.surface_eff.b,
                pal.glass_alpha,
            )
        } else {
            pal.surface_eff
        };
        fill_rect(pm, layout.canvas_outer, gutter_fill);
    }

    let split_active = is_split_active(layout);
    let has_split_headers =
        split_active && (!layout.split_left_header.is_empty() || !layout.split_right_header.is_empty());
    let focused_pane = state.split_focused_pane.unwrap_or(SplitPane::Left);
    let radius = if in_chrome { theme.canvas_radius * dpi } else { 0.0 };

    if !layout.primary_webview.is_empty() {
        let is_focused = split_active && focused_pane == SplitPane::Left;
        draw_viewport_frame(
            pm,
            layout.primary_webview,
            layout.canvas_outer,
            radius,
            pal,
            theme.accent,
            is_focused,
            !has_split_headers,
            in_chrome,
            dpi,
        );
    }

    if let Some(secondary) = layout.secondary_webview {
        if !secondary.is_empty() {
            let is_focused = focused_pane == SplitPane::Right;
            draw_viewport_frame(
                pm,
                secondary,
                layout.canvas_outer,
                radius,
                pal,
                theme.accent,
                is_focused,
                !has_split_headers,
                in_chrome,
                dpi,
            );
        }
    }

    if split_active {
        draw_split_headers(pm, state, pal, dpi, focused_pane, icons, text);
    }

    if let Some(divider) = layout.split_divider {
        if !divider.is_empty() {
            let grip_w = scale_px(3, dpi).min(divider.w).max(1);
            let grip_h = scale_px(32, dpi).min(divider.h).max(1);
            let grip = Rect::new(
                divider.x + (divider.w - grip_w) / 2,
                divider.y + (divider.h - grip_h) / 2,
                grip_w,
                grip_h,
            );
            let grip_muted = Color::rgba(theme.muted_fg.r, theme.muted_fg.g, theme.muted_fg.b, 0x73)
                .opaque_over(pal.surface_eff);
            let grip_color = if state.hovered_target == HitTarget::SplitDivider {
                mix_color(grip_muted, theme.accent, state.motion.hover_alpha)
            } else {
                grip_muted
            };
            draw_rounded_rect(pm, grip, grip_w as f32 * 0.5, Some(grip_color), None);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_split_headers(
    pm: &mut tiny_skia::PixmapMut<'_>,
    state: &ChromeRenderState<'_>,
    pal: &ChromePalette,
    dpi: f32,
    focused_pane: SplitPane,
    icons: &mut IconCache,
    text: &mut TextPainter,
) {
    let layout = state.layout;
    let theme = state.theme;
    let hover_a = state.motion.hover_alpha.clamp(0.0, 1.0);
    let ctrl_r = (theme.ctrl_radius * dpi).min(6.0 * dpi);
    let btn_icon_sz = scale_px(11, dpi).max(1) as u32;
    let (left_title, right_title) = state.split_titles.unwrap_or(("Sol Panel", "Sağ Panel"));

    for (hdr, title, is_focused, close_r, close_target, swap_r_opt) in [
        (
            layout.split_left_header,
            left_title,
            focused_pane == SplitPane::Left,
            layout.split_left_close,
            HitTarget::SplitCloseLeft,
            Some(layout.split_swap_btn),
        ),
        (
            layout.split_right_header,
            right_title,
            focused_pane == SplitPane::Right,
            layout.split_right_close,
            HitTarget::SplitCloseRight,
            None,
        ),
    ] {
        if hdr.is_empty() {
            continue;
        }
        let bg = if is_focused {
            pal.tab_active_eff
        } else {
            pal.input_bg_eff
        };
        let (ft, fb) = pill_sheen(bg, pal, if is_focused { 0.08 } else { 0.04 });
        let hdr_r = if theme.canvas_radius > 0.0 {
            (theme.canvas_radius * dpi).min(hdr.h as f32 * 0.45)
        } else {
            0.0
        };
        if hdr_r > 0.5 {
            let ext_h = hdr.h + hdr_r.ceil() as i32;
            let rounded_top = Rect::new(hdr.x, hdr.y, hdr.w, ext_h);
            draw_glass_pill_clipped(
                pm,
                rounded_top,
                hdr_r,
                ft,
                fb,
                scale_alpha(pal.specular_top, if is_focused { 0.85 } else { 0.45 }),
                if is_focused {
                    pal.accent_border_eff
                } else {
                    pal.border_eff
                },
                1.0,
                hdr,
            );
        } else {
            fill_rect_linear_v(pm, hdr, ft, fb);
        }
        draw_hline_clipped(
            pm,
            hdr.x,
            hdr.right(),
            hdr.bottom() - 1,
            if is_focused {
                pal.accent_border_eff
            } else {
                pal.border_eff
            },
            hdr,
        );
        if is_focused {
            let ind_h = scale_px(2, dpi).max(2);
            let ind_inset = if hdr_r > 0.5 {
                (hdr_r * 0.55).round() as i32
            } else {
                0
            }
            .min(hdr.w / 4);
            let ind_w = (hdr.w - 2 * ind_inset).max(0);
            if ind_w > 0 {
                let ind = Rect::new(hdr.x + ind_inset, hdr.y, ind_w, ind_h.min(hdr.h));
                if hdr_r > 0.5 {
                    draw_rounded_rect_clipped(
                        pm,
                        ind,
                        ind.h as f32 * 0.5,
                        Some(theme.accent),
                        None,
                        hdr,
                    );
                } else {
                    fill_rect(pm, ind, theme.accent);
                }
            }
        }

        let mut right_limit = hdr.right() - scale_px(6, dpi);
        if !close_r.is_empty() {
            draw_icon_button(
                pm,
                close_r,
                IconId::Close,
                btn_icon_sz,
                state.hovered_target == close_target,
                false,
                hover_a,
                theme,
                pal,
                ctrl_r,
                hdr,
                icons,
            );
            right_limit = close_r.x - scale_px(4, dpi);
        }
        if let Some(swap_r) = swap_r_opt {
            if !swap_r.is_empty() {
                draw_icon_button(
                    pm,
                    swap_r,
                    IconId::Swap,
                    btn_icon_sz,
                    state.hovered_target == HitTarget::SplitSwap,
                    false,
                    hover_a,
                    theme,
                    pal,
                    ctrl_r,
                    hdr,
                    icons,
                );
                right_limit = swap_r.x - scale_px(4, dpi);
            }
        }

        let tx = hdr.x + scale_px(8, dpi);
        let tw = (right_limit - tx).max(0);
        if tw > 0 {
            let title_rect = Rect::new(tx, hdr.y, tw, hdr.h);
            let fg = if is_focused { theme.fg } else { theme.muted_fg };
            text.draw_line(
                pm,
                title,
                title_rect,
                10.5 * dpi,
                fg,
                false,
                is_focused,
                TextAlign::Left,
                title_rect,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_viewport_frame(
    pm: &mut tiny_skia::PixmapMut<'_>,
    viewport: Rect,
    canvas_outer: Rect,
    radius: f32,
    pal: &ChromePalette,
    accent: Color,
    is_focused_split: bool,
    draw_split_bar: bool,
    draw_border: bool,
    dpi: f32,
) {
    if !draw_border {
        fill_rect(pm, viewport, pal.base_bg);
        return;
    }
    draw_rounded_rect(pm, viewport, radius, Some(pal.base_bg), None);

    // Stroke the 1 px viewport border outside `viewport` inside the 6 px gutter
    // so the live child WebView2 HWND never occludes the border or split outline.
    let border_color = if is_focused_split {
        pal.accent_border_eff
    } else {
        pal.border_eff
    };
    let outer_raw = Rect::new(
        viewport.x.saturating_sub(1),
        viewport.y.saturating_sub(1),
        viewport.w.saturating_add(2),
        viewport.h.saturating_add(2),
    );
    let outer = intersect_rect(outer_raw, canvas_outer);
    if !outer.is_empty() {
        let outer_r = if radius > 0.0 { radius + 1.0 } else { 0.0 };
        draw_rounded_rect(pm, outer, outer_r, None, Some((border_color, 1.0)));
    }

    if is_focused_split && draw_split_bar {
        let bar_h = scale_px(2, dpi).max(2);
        let inset = scale_px(10, dpi).min(viewport.w / 4);
        let bar_w = (viewport.w - 2 * inset).max(0);
        if bar_w > 0 {
            let bar_y = (viewport.y - 1 - bar_h).max(canvas_outer.y);
            let bar = Rect::new(viewport.x + inset, bar_y, bar_w, bar_h);
            draw_rounded_rect(pm, bar, bar_h as f32 * 0.5, Some(accent), None);
        }
    }
}

fn draw_top_bar(
    pm: &mut tiny_skia::PixmapMut<'_>,
    state: &ChromeRenderState<'_>,
    pal: &ChromePalette,
    dpi: f32,
    icons: &mut IconCache,
    text: &mut TextPainter,
) {
    let layout = state.layout;
    let theme = state.theme;
    let top = layout.top_bar;
    let icon_sz = scale_px(15, dpi).max(1) as u32;
    let ctrl_r = theme.ctrl_radius * dpi;
    let hover_a = state.motion.hover_alpha.clamp(0.0, 1.0);

    if pal.is_glass {
        fill_rect_linear_v(pm, top, pal.bar_bg_top, pal.bar_bg_bot);
        let glow_r = (top.w as f32 * 0.42).max(160.0);
        fill_radial_glow_mode(
            pm,
            top,
            top.x as f32 + top.w as f32 * 0.16,
            top.y as f32 - 4.0,
            glow_r,
            scale_alpha(pal.ambient_glow, 0.55),
            pal.use_transparent_glass,
        );
        fill_radial_glow_mode(
            pm,
            top,
            top.x as f32 + top.w as f32 * 0.58,
            top.y as f32 - 6.0,
            glow_r * 0.85,
            scale_alpha(pal.secondary_glow, 0.45),
            pal.use_transparent_glass,
        );
        if !layout.is_top_tabs {
            draw_hline_clipped(
                pm,
                top.x,
                top.right(),
                top.y,
                scale_alpha(pal.specular_top, 0.55),
                top,
            );
        }
    } else {
        fill_rect(pm, top, pal.surface_eff);
    }
    if state.is_private && top.w > 0 && top.h > 0 {
        fill_rect(pm, top, PRIVATE_BAR_WASH);
        let strip_h = scale_px(2, dpi).max(2).min(top.h);
        fill_rect(pm, Rect::new(top.x, top.y, top.w, strip_h), PRIVATE_BAR_ACCENT);
    }
    let sep = Rect::new(top.x, top.bottom() - 1, top.w, 1);
    fill_rect(pm, sep, pal.border_eff);

    // Glowing 2px accent loading progress bar along the bottom edge of top_bar.
    let bar_alpha = if state.loading_bar_alpha > 0.005 {
        state.loading_bar_alpha.clamp(0.0, 1.0)
    } else if state.is_loading {
        1.0
    } else {
        0.0
    };
    if bar_alpha > 0.005 && (state.is_loading || state.loading_progress > 0.0) && top.w > 0 && top.h > 0 {
        let prog = if state.loading_progress.is_finite() {
            state.loading_progress.clamp(0.05, 1.0)
        } else {
            0.35
        };
        let bar_w = ((top.w as f32) * prog).round().clamp(1.0, top.w as f32) as i32;
        let bar_h = scale_px(2, dpi).max(2).min(top.h);
        let glow_h = (bar_h + scale_px(2, dpi)).min(top.h);
        fill_rect(
            pm,
            Rect::new(top.x, top.bottom() - glow_h, bar_w, glow_h),
            scale_alpha(theme.accent, 0.28 * bar_alpha),
        );
        fill_rect(
            pm,
            Rect::new(top.x, top.bottom() - bar_h, bar_w, bar_h),
            scale_alpha(theme.accent, bar_alpha),
        );
    }

    // Left navigation icon buttons.
    draw_icon_button(
        pm,
        layout.sidebar_toggle_btn,
        IconId::Sidebar,
        icon_sz,
        state.hovered_target == HitTarget::SidebarToggle,
        state.sidebar_expanded,
        hover_a,
        theme,
        pal,
        ctrl_r,
        top,
        icons,
    );
    draw_icon_button_ex(
        pm,
        layout.back_btn,
        IconId::Back,
        icon_sz,
        state.hovered_target == HitTarget::Back,
        false,
        state.can_go_back,
        hover_a,
        theme,
        pal,
        ctrl_r,
        top,
        icons,
    );
    draw_icon_button_ex(
        pm,
        layout.forward_btn,
        IconId::Forward,
        icon_sz,
        state.hovered_target == HitTarget::Forward,
        false,
        state.can_go_forward,
        hover_a,
        theme,
        pal,
        ctrl_r,
        top,
        icons,
    );
    draw_icon_button(
        pm,
        layout.reload_btn,
        if state.is_loading {
            IconId::Stop
        } else {
            IconId::Reload
        },
        icon_sz,
        state.hovered_target == HitTarget::Reload,
        false,
        hover_a,
        theme,
        pal,
        ctrl_r,
        top,
        icons,
    );
    draw_icon_button(
        pm,
        layout.home_btn,
        IconId::Home,
        icon_sz,
        state.hovered_target == HitTarget::Home,
        false,
        hover_a,
        theme,
        pal,
        ctrl_r,
        top,
        icons,
    );

    // URL box.
    if !layout.url_box.is_empty() {
        draw_url_box(pm, state, pal, dpi, icons, text);
    }

    // Shield pill.
    if !layout.shield_btn.is_empty() {
        draw_shield_pill(pm, state, pal, dpi, icons, text);
    }

    // Zoom pill.
    if !layout.zoom_btn.is_empty() {
        draw_zoom_pill(pm, state, pal, dpi, text);
    }

    // Password vault key button (with subtle accent highlight & match badge when matches > 0).
    if !layout.passwords_btn.is_empty() {
        draw_passwords_button(pm, state, pal, dpi, icons, text);
    }

    // Downloads button with progress indicator / badge.
    if !layout.downloads_btn.is_empty() {
        draw_downloads_button(pm, state, pal, dpi, icons, text);
    }

    // Global Media Hub button (visible whenever >= 1 tab across any workspace plays audio or is muted).
    if !layout.media_hub_btn.is_empty() {
        draw_media_hub_button(pm, state, pal, dpi, icons, text);
    }

    // Game / Flow focus mode bolt button.
    if !layout.game_mode_btn.is_empty() {
        draw_icon_button(
            pm,
            layout.game_mode_btn,
            IconId::Bolt,
            icon_sz,
            state.hovered_target == HitTarget::GameMode,
            state.game_flow_mode,
            hover_a,
            theme,
            pal,
            ctrl_r,
            top,
            icons,
        );
    }

    // Workspace icon buttons in Row 2 when using classic top tabs.
    if layout.is_top_tabs {
        for &(ws_id, ws_rect) in &layout.workspace_rects {
            if ws_rect.is_empty() {
                continue;
            }
            let is_active = ws_id == state.active_workspace_id;
            let is_drop_target = state.drag_hover_workspace == Some(ws_id);
            let is_hovered = state.hovered_target == HitTarget::Workspace(ws_id);
            let (fill, border, icon_tint) = if is_drop_target {
                (pal.accent_soft_eff, theme.accent, theme.accent)
            } else if is_active {
                (pal.accent_soft_eff, pal.accent_border_eff, theme.accent)
            } else if is_hovered {
                (
                    mix_color(pal.input_bg_eff, pal.hover_eff, hover_a),
                    pal.border_eff,
                    mix_color(theme.muted_fg, theme.fg, hover_a),
                )
            } else {
                (pal.input_bg_eff, pal.border_eff, theme.muted_fg)
            };
            let (fill_top, fill_bot) =
                pill_sheen(fill, pal, if is_active || is_drop_target { 0.09 } else { 0.05 });
            let spec = scale_alpha(
                pal.specular_top,
                if is_active || is_drop_target {
                    1.0
                } else if is_hovered {
                    0.45 + (0.78 - 0.45) * hover_a
                } else {
                    0.45
                },
            );
            if is_drop_target {
                let halo = Rect::new(
                    ws_rect.x - 1,
                    ws_rect.y - 1,
                    ws_rect.w + 2,
                    ws_rect.h + 2,
                );
                draw_rounded_rect_clipped(
                    pm,
                    halo,
                    ctrl_r + 1.0,
                    None,
                    Some((scale_alpha(theme.accent, 0.38), (2.2 * dpi).max(2.0))),
                    top,
                );
            }
            let stroke_w = if is_drop_target {
                (1.6 * dpi).max(1.5)
            } else {
                1.0
            };
            draw_glass_pill(pm, ws_rect, ctrl_r, fill_top, fill_bot, spec, border, stroke_w);
            let ws_name = state
                .workspaces
                .iter()
                .find(|w| w.id == ws_id)
                .map_or("", |w| w.name.as_str());
            let ws_icon = workspace_icon(ws_name);
            let ws_icon_sz = scale_px(13, dpi).max(1) as u32;
            let ix = ws_rect.x + (ws_rect.w - ws_icon_sz as i32) / 2;
            let iy = ws_rect.y + (ws_rect.h - ws_icon_sz as i32) / 2;
            draw_icon(pm, icons, ws_icon, ws_icon_sz, icon_tint, ix, iy, ws_rect, 1.0);
            if state.audio_workspace_ids.contains(&ws_id) {
                let dot_sz = scale_px(6, dpi).max(5);
                let ring = scale_px(1, dpi).max(1);
                let outer = dot_sz + ring * 2;
                let dx = (ws_rect.right() - dot_sz - scale_px(1, dpi)).max(ws_rect.x);
                let dy = ws_rect.y + scale_px(1, dpi);
                draw_rounded_rect_clipped(
                    pm,
                    Rect::new(dx - ring, dy - ring, outer, outer),
                    outer as f32 * 0.5,
                    Some(pal.surface_eff),
                    None,
                    top,
                );
                draw_rounded_rect_clipped(
                    pm,
                    Rect::new(dx, dy, dot_sz, dot_sz),
                    dot_sz as f32 * 0.5,
                    Some(theme.accent),
                    None,
                    top,
                );
            }
        }
    }

    // Split View toggle button.
    let split_active = is_split_active(layout);
    draw_icon_button(
        pm,
        layout.split_btn,
        IconId::Split,
        icon_sz,
        state.hovered_target == HitTarget::SplitToggle,
        split_active,
        hover_a,
        theme,
        pal,
        ctrl_r,
        top,
        icons,
    );

    // RAM pill.
    if !layout.ram_btn.is_empty() {
        let hovered = state.hovered_target == HitTarget::RamPill;
        let fill = if hovered {
            mix_color(pal.input_bg_eff, pal.hover_eff, hover_a)
        } else {
            pal.input_bg_eff
        };
        let (fill_top, fill_bot) =
            pill_sheen(fill, pal, if hovered { 0.05 + 0.03 * hover_a } else { 0.05 });
        let border = if hovered {
            mix_color(pal.border_eff, pal.accent_border_eff, hover_a)
        } else {
            pal.border_eff
        };
        let spec = scale_alpha(
            pal.specular_top,
            if hovered { 0.65 + 0.30 * hover_a } else { 0.65 },
        );
        draw_glass_pill(
            pm,
            layout.ram_btn,
            ctrl_r,
            fill_top,
            fill_bot,
            spec,
            border,
            1.0,
        );
        let ram_label = format!("{} MB", state.ram_mb);
        let fg = if hovered {
            mix_color(theme.muted_fg, theme.fg, hover_a)
        } else {
            theme.muted_fg
        };
        text.draw_line(
            pm,
            &ram_label,
            layout.ram_btn,
            10.0 * dpi,
            fg,
            true,
            false,
            TextAlign::Center,
            layout.ram_btn,
        );
    }

    // Settings button in Row 2 when using classic top tabs.
    if layout.is_top_tabs {
        draw_icon_button(
            pm,
            layout.settings_btn,
            IconId::Settings,
            icon_sz,
            state.hovered_target == HitTarget::Settings,
            false,
            hover_a,
            theme,
            pal,
            ctrl_r,
            top,
            icons,
        );
    }

    // Menu icon.
    draw_icon_button(
        pm,
        layout.menu_btn,
        IconId::Menu,
        icon_sz,
        state.hovered_target == HitTarget::Menu,
        false,
        hover_a,
        theme,
        pal,
        ctrl_r,
        top,
        icons,
    );

    if !layout.is_top_tabs {
        // Flush-right window caption buttons.
        let win_icon_sz = scale_px(13, dpi).max(1) as u32;
        draw_window_button(
            pm,
            layout.win_min_btn,
            IconId::WinMin,
            win_icon_sz,
            state.hovered_target == HitTarget::WinMin,
            false,
            hover_a,
            theme,
            pal,
            top,
            icons,
        );
        draw_window_button(
            pm,
            layout.win_max_btn,
            if state.is_maximized {
                IconId::WinRestore
            } else {
                IconId::WinMax
            },
            win_icon_sz,
            state.hovered_target == HitTarget::WinMax,
            false,
            hover_a,
            theme,
            pal,
            top,
            icons,
        );
        draw_window_button(
            pm,
            layout.win_close_btn,
            IconId::WinClose,
            win_icon_sz,
            state.hovered_target == HitTarget::WinClose,
            true,
            hover_a,
            theme,
            pal,
            top,
            icons,
        );
    }

    if state.external_tab_drop_target {
        draw_tab_transfer_banner(
            pm,
            state,
            pal,
            dpi,
            icons,
            text,
            "Sekmeyi bu pencereye bırakın",
            238,
        );
    } else if state.drag_merge_ready {
        draw_tab_transfer_banner(
            pm,
            state,
            pal,
            dpi,
            icons,
            text,
            "Diğer pencereye birleştirmek için bırakın",
            296,
        );
    } else if state.drag_detach_ready {
        draw_tab_transfer_banner(
            pm,
            state,
            pal,
            dpi,
            icons,
            text,
            "Ayrı pencerede açmak için bırakın",
            254,
        );
    }
}

/// Returns `(pill_bg, pill_fg, pill_border, hard_offset_shadow)` for the floating
/// tab tear-off / cross-window merge banner with WCAG AA `>= 4.5:1` foreground contrast across
/// all 8 curated themes (including `D1c` Swiss Warm Newsprint comic-paper ink outline + hard
/// offset shadow).
pub fn detach_banner_palette(theme: &ThemeTokens) -> (Color, Color, Color, Option<Color>) {
    let pill_bg = theme.accent;
    let pill_fg = theme.accent_fg();
    if theme.id == crate::theme::ThemeId::SwissNewsprint {
        (pill_bg, pill_fg, theme.fg, Some(theme.fg))
    } else if theme.is_swiss() {
        let border = Color::rgba(pill_fg.r, pill_fg.g, pill_fg.b, 0x45).opaque_over(pill_bg);
        (pill_bg, pill_fg, border, None)
    } else {
        let border = Color::rgba(pill_fg.r, pill_fg.g, pill_fg.b, 0x40).opaque_over(pill_bg);
        (pill_bg, pill_fg, border, None)
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_tab_transfer_banner(
    pm: &mut tiny_skia::PixmapMut<'_>,
    state: &ChromeRenderState<'_>,
    pal: &ChromePalette,
    dpi: f32,
    icons: &mut IconCache,
    text: &mut TextPainter,
    label: &str,
    pill_w_logical: i32,
) {
    let top = state.layout.top_bar;
    if top.is_empty() {
        return;
    }
    let theme = state.theme;
    let (pill_bg, pill_fg, pill_border, hard_shadow) = detach_banner_palette(theme);
    let pad_outer = scale_px(8, dpi);
    let max_w = (top.w - 2 * pad_outer).max(1);
    let pill_w = scale_px(pill_w_logical, dpi).min(max_w);
    let max_h = (top.h - scale_px(6, dpi)).max(16).min(top.h);
    let pill_h = scale_px(28, dpi).min(max_h);
    let pill_x = top.x + (top.w - pill_w) / 2;
    let pill_y = top.y + (top.h - pill_h) / 2;
    let pill_rect = Rect::new(pill_x, pill_y, pill_w, pill_h);
    let pill_r = if theme.id == crate::theme::ThemeId::SwissNewsprint {
        (theme.ctrl_radius * dpi).min(4.0 * dpi)
    } else if pal.is_swiss {
        (theme.ctrl_radius * dpi).min(pill_h as f32 * 0.5)
    } else {
        pill_h as f32 * 0.5
    };

    if let Some(shadow_col) = hard_shadow {
        let off = scale_px(2, dpi).max(2);
        let shadow_rect = Rect::new(pill_rect.x + off, pill_rect.y + off, pill_rect.w, pill_rect.h);
        draw_rounded_rect_clipped(pm, shadow_rect, pill_r, Some(shadow_col), None, top);
    } else if pal.is_glass {
        let halo = Rect::new(
            pill_rect.x - 2,
            pill_rect.y - 2,
            pill_rect.w + 4,
            pill_rect.h + 4,
        );
        draw_rounded_rect_clipped(
            pm,
            halo,
            pill_r + 2.0,
            Some(scale_alpha(pill_bg, 0.28)),
            None,
            top,
        );
    }

    let stroke_w = if theme.id == crate::theme::ThemeId::SwissNewsprint {
        (1.6 * dpi).max(1.5)
    } else {
        1.0
    };
    draw_rounded_rect_clipped(
        pm,
        pill_rect,
        pill_r,
        Some(pill_bg),
        Some((pill_border, stroke_w)),
        top,
    );
    if pal.is_glass {
        draw_specular_top_edge(
            pm,
            pill_rect,
            pill_r,
            scale_alpha(pal.specular_top, 0.85),
            top,
        );
    }

    let icon_sz = scale_px(13, dpi).max(10) as u32;
    let pad_x = scale_px(11, dpi);
    let ix = pill_rect.x + pad_x;
    let iy = pill_rect.y + (pill_rect.h - icon_sz as i32) / 2;
    if pill_rect.w >= scale_px(80, dpi) {
        draw_icon(
            pm,
            icons,
            IconId::WinRestore,
            icon_sz,
            pill_fg,
            ix,
            iy,
            pill_rect,
            1.0,
        );
    }
    let tx = if pill_rect.w >= scale_px(80, dpi) {
        ix + icon_sz as i32 + scale_px(6, dpi)
    } else {
        pill_rect.x + scale_px(4, dpi)
    };
    let tw = (pill_rect.right() - pad_x - tx).max(0);
    if tw > 0 {
        let label_rect = Rect::new(tx, pill_rect.y, tw, pill_rect.h);
        text.draw_line(
            pm,
            label,
            label_rect,
            11.0 * dpi,
            pill_fg,
            false,
            true,
            TextAlign::Left,
            pill_rect,
        );
    }
}

fn draw_bookmarks_bar(
    pm: &mut tiny_skia::PixmapMut<'_>,
    state: &ChromeRenderState<'_>,
    pal: &ChromePalette,
    dpi: f32,
    icons: &mut IconCache,
    text: &mut TextPainter,
) {
    let layout = state.layout;
    let bar = layout.bookmarks_bar;
    if bar.is_empty() {
        return;
    }
    let theme = state.theme;
    let hover_a = state.motion.hover_alpha.clamp(0.0, 1.0);
    let chip_r = (theme.ctrl_radius * dpi).min(bar.h as f32 * 0.45);

    if pal.is_glass {
        fill_rect_linear_v(pm, bar, pal.bar_bg_bot, pal.bar_bg_bot);
    } else {
        fill_rect(pm, bar, pal.surface_eff);
    }
    if state.is_private {
        fill_rect(pm, bar, PRIVATE_BAR_WASH);
    }
    // Subtle bottom hairline divider separating bookmarks bar from the webview gutter.
    fill_rect(pm, Rect::new(bar.x, bar.bottom() - 1, bar.w, 1), pal.border_eff);

    if state.tab_drag_hover_bookmarks_bar && state.tab_drag_hover_bookmark_folder.is_none() {
        let drop_rect = Rect::new(
            bar.x + scale_px(2, dpi),
            bar.y + scale_px(2, dpi),
            (bar.w - scale_px(4, dpi)).max(1),
            (bar.h - scale_px(4, dpi)).max(1),
        );
        draw_rounded_rect(
            pm,
            drop_rect,
            chip_r,
            Some(scale_alpha(theme.accent, 0.14)),
            Some((theme.accent, (1.5 * dpi).max(1.5))),
        );
    }

    if state.bookmark_bar_entries.is_empty() {
        let pad_x = scale_px(10, dpi);
        let hint_rect = Rect::new(bar.x + pad_x, bar.y, (bar.w - 2 * pad_x).max(0), bar.h - 1);
        if !hint_rect.is_empty() {
            text.draw_line(
                pm,
                "Henüz yer imi yok — adres çubuğundaki ★ ile ekleyebilirsiniz",
                hint_rect,
                10.5 * dpi,
                theme.muted_fg,
                false,
                false,
                TextAlign::Left,
                hint_rect,
            );
        }
        return;
    }

    if bar.h < scale_px(18, dpi) {
        return;
    }

    let base_icon_sz = scale_px(14, dpi).max(10);
    let chev_sz = scale_px(10, dpi).max(8) as u32;
    let pad_l = scale_px(6, dpi);
    let pad_r = scale_px(6, dpi);
    let ico_gap = scale_px(5, dpi);

    for &(idx, chip_rect) in &layout.bookmark_bar_items {
        let Some(slot) = state.bookmark_bar_entries.get(idx) else {
            continue;
        };
        if chip_rect.is_empty() {
            continue;
        }
        let icon_sz = base_icon_sz.min(chip_rect.h.max(1)) as u32;
        let is_dragged = state.bookmark_drag_source_idx == Some(idx);
        let is_folder_drop_target = state.bookmark_drag_hover_folder == Some(idx)
            || state.tab_drag_hover_bookmark_folder == Some(idx);
        let hovered = state.hovered_target == HitTarget::BookmarkBarItem(idx);
        if is_folder_drop_target {
            let halo = Rect::new(
                chip_rect.x - 1,
                chip_rect.y - 1,
                chip_rect.w + 2,
                chip_rect.h + 2,
            );
            draw_rounded_rect_clipped(
                pm,
                halo,
                chip_r + 1.0,
                None,
                Some((scale_alpha(theme.accent, 0.36), (2.2 * dpi).max(2.0))),
                bar,
            );
            draw_rounded_rect(
                pm,
                chip_rect,
                chip_r,
                Some(pal.accent_soft_eff),
                Some((theme.accent, (1.6 * dpi).max(1.5))),
            );
        } else if is_dragged {
            let (ft, fb) = pill_sheen(pal.accent_soft_eff, pal, 0.08);
            if pal.is_glass {
                draw_glass_pill(
                    pm,
                    chip_rect,
                    chip_r,
                    ft,
                    fb,
                    scale_alpha(pal.specular_top, 0.9),
                    pal.accent_border_eff,
                    1.0,
                );
            } else {
                draw_rounded_rect(
                    pm,
                    chip_rect,
                    chip_r,
                    Some(pal.accent_soft_eff),
                    Some((pal.accent_border_eff, 1.0)),
                );
            }
        } else if hovered {
            if pal.is_glass {
                let (ft, fb) = pill_sheen(pal.hover_eff, pal, 0.065);
                draw_glass_pill(
                    pm,
                    chip_rect,
                    chip_r,
                    scale_alpha(ft, hover_a),
                    scale_alpha(fb, hover_a),
                    scale_alpha(pal.specular_top, 0.72 * hover_a),
                    scale_alpha(pal.border_eff, hover_a),
                    1.0,
                );
            } else {
                draw_rounded_rect(
                    pm,
                    chip_rect,
                    chip_r,
                    Some(scale_alpha(pal.hover_eff, hover_a)),
                    Some((scale_alpha(pal.border_eff, hover_a), 1.0)),
                );
            }
        }

        let ix = chip_rect.x + pad_l;
        let iy = chip_rect.y + (chip_rect.h - icon_sz as i32) / 2;

        match slot {
            BookmarkBarSlot::Folder { group_name, .. } => {
                let folder_tint = if hovered { theme.accent } else { theme.muted_fg };
                draw_icon(
                    pm,
                    icons,
                    IconId::Folder,
                    icon_sz,
                    folder_tint,
                    ix,
                    iy,
                    chip_rect,
                    1.0,
                );
                let cx = (chip_rect.right() - pad_r - chev_sz as i32).max(ix + icon_sz as i32);
                let cy = chip_rect.y + (chip_rect.h - chev_sz as i32) / 2;
                let tx = ix + icon_sz as i32 + ico_gap;
                let tw = (cx - scale_px(3, dpi) - tx).max(0);
                if tw > 0 {
                    let text_rect = Rect::new(tx, chip_rect.y, tw, chip_rect.h);
                    text.draw_line(
                        pm,
                        group_name,
                        text_rect,
                        11.0 * dpi,
                        theme.fg,
                        false,
                        false,
                        TextAlign::Left,
                        text_rect,
                    );
                }
                if cx + chev_sz as i32 <= chip_rect.right() {
                    draw_icon(
                        pm,
                        icons,
                        IconId::ChevronDown,
                        chev_sz,
                        theme.muted_fg,
                        cx,
                        cy,
                        chip_rect,
                        0.85,
                    );
                }
            }
            BookmarkBarSlot::Item(bm) => {
                let domain_opt = extract_domain(&bm.url).map(|d| d.to_ascii_lowercase());
                let fav_pm = domain_opt.as_deref().and_then(|dom| {
                    state
                        .domain_favicons
                        .get(dom)
                        .and_then(|opt| opt.as_ref())
                        .or_else(|| {
                            state.tabs.iter().find_map(|t| {
                                extract_domain(&t.url)
                                    .filter(|td| td.eq_ignore_ascii_case(dom))
                                    .and_then(|_| state.tab_favicons.get(&t.id))
                            })
                        })
                });

                let title_str = if !bm.title.trim().is_empty() {
                    bm.title.trim()
                } else if let Some(ref dom) = domain_opt {
                    dom.as_str()
                } else {
                    bm.url.trim()
                };

                if let Some(fav) = fav_pm {
                    blit_favicon_clipped(pm, fav, ix, iy, icon_sz, chip_rect, 1.0);
                } else {
                    let badge_rect = Rect::new(ix, iy, icon_sz as i32, icon_sz as i32);
                    let badge_r = (theme.ctrl_radius * dpi * 0.5).clamp(2.0, 4.0 * dpi);
                    draw_rounded_rect_clipped(
                        pm,
                        badge_rect,
                        badge_r,
                        Some(pal.input_bg_eff),
                        Some((pal.border_eff, 1.0)),
                        bar,
                    );
                    let letter = title_str
                        .chars()
                        .next()
                        .map(|c| {
                            if c == 'i' {
                                "İ".to_string()
                            } else {
                                c.to_uppercase().collect()
                            }
                        })
                        .unwrap_or_else(|| "B".to_string());
                    text.draw_line(
                        pm,
                        &letter,
                        badge_rect,
                        8.5 * dpi,
                        theme.fg,
                        false,
                        true,
                        TextAlign::Center,
                        badge_rect,
                    );
                }

                let tx = ix + icon_sz as i32 + ico_gap;
                let tw = (chip_rect.right() - pad_r - tx).max(0);
                if tw > 0 {
                    let text_rect = Rect::new(tx, chip_rect.y, tw, chip_rect.h);
                    text.draw_line(
                        pm,
                        title_str,
                        text_rect,
                        11.0 * dpi,
                        theme.fg,
                        false,
                        false,
                        TextAlign::Left,
                        text_rect,
                    );
                }
            }
        }
    }

    if state.bookmark_drag_hover_folder.is_none() {
        if let Some(ins_x) = state.bookmark_drag_insert_x {
            let bar_w = scale_px(2, dpi).max(2);
            let pad_y = scale_px(3, dpi);
            let ins_h = (bar.h - 2 * pad_y - 1).max(4);
            let min_x = bar.x + scale_px(2, dpi);
            let max_x = (bar.right() - scale_px(2, dpi) - bar_w).max(min_x);
            let clamped_x = (ins_x - bar_w / 2).clamp(min_x, max_x);
            let ins_rect = Rect::new(clamped_x, bar.y + pad_y, bar_w, ins_h);
            draw_rounded_rect(pm, ins_rect, bar_w as f32 * 0.5, Some(theme.accent), None);
        }
    }

    if !layout.bookmarks_bar_overflow.is_empty() {
        let ov = layout.bookmarks_bar_overflow;
        let hovered = state.hovered_target == HitTarget::BookmarkBarOverflow;
        let fill = if hovered {
            mix_color(pal.input_bg_eff, pal.hover_eff, hover_a)
        } else {
            pal.input_bg_eff
        };
        let border = if hovered {
            mix_color(pal.border_eff, pal.accent_border_eff, hover_a)
        } else {
            pal.border_eff
        };
        if pal.is_glass {
            let (ft, fb) = pill_sheen(fill, pal, if hovered { 0.08 } else { 0.045 });
            draw_glass_pill(
                pm,
                ov,
                chip_r,
                ft,
                fb,
                scale_alpha(pal.specular_top, if hovered { 0.85 } else { 0.55 }),
                border,
                1.0,
            );
        } else {
            draw_rounded_rect(pm, ov, chip_r, Some(fill), Some((border, 1.0)));
        }
        let ov_fg = if hovered { theme.fg } else { theme.muted_fg };
        text.draw_line(pm, "»", ov, 12.0 * dpi, ov_fg, false, true, TextAlign::Center, ov);
    }
}

fn draw_zoom_pill(
    pm: &mut tiny_skia::PixmapMut<'_>,
    state: &ChromeRenderState<'_>,
    pal: &ChromePalette,
    dpi: f32,
    text: &mut TextPainter,
) {
    let rect = state.layout.zoom_btn;
    let theme = state.theme;
    let hovered = state.hovered_target == HitTarget::ZoomPill;
    let is_custom = state.zoom_percent != state.default_zoom_percent;
    let hover_a = state.motion.hover_alpha.clamp(0.0, 1.0);
    let fill = if is_custom {
        pal.accent_soft_eff
    } else if hovered {
        mix_color(pal.input_bg_eff, pal.hover_eff, hover_a)
    } else {
        pal.input_bg_eff
    };
    let (ft, fb) = pill_sheen(fill, pal, if is_custom { 0.08 } else { 0.045 });
    let border = if is_custom || hovered {
        pal.accent_border_eff
    } else {
        pal.border_eff
    };
    draw_glass_pill(
        pm,
        rect,
        theme.ctrl_radius * dpi,
        ft,
        fb,
        scale_alpha(pal.specular_top, if is_custom { 0.9 } else { 0.65 }),
        border,
        1.0,
    );
    let label = format!("{}%", state.zoom_percent.clamp(25, 500));
    let fg = if is_custom || hovered {
        theme.fg
    } else {
        theme.muted_fg
    };
    text.draw_line(pm, &label, rect, 9.5 * dpi, fg, true, is_custom, TextAlign::Center, rect);
}

fn draw_downloads_button(
    pm: &mut tiny_skia::PixmapMut<'_>,
    state: &ChromeRenderState<'_>,
    pal: &ChromePalette,
    dpi: f32,
    icons: &mut IconCache,
    text: &mut TextPainter,
) {
    let rect = state.layout.downloads_btn;
    let theme = state.theme;
    let active = state.active_downloads_count > 0;
    let hovered = state.hovered_target == HitTarget::Downloads;
    let icon_sz = scale_px(14, dpi).max(1) as u32;
    draw_icon_button(
        pm,
        rect,
        IconId::Download,
        icon_sz,
        hovered,
        active,
        state.motion.hover_alpha.clamp(0.0, 1.0),
        theme,
        pal,
        theme.ctrl_radius * dpi,
        state.layout.top_bar,
        icons,
    );
    if active {
        let pad = scale_px(4, dpi);
        let track_w = (rect.w - 2 * pad).max(4);
        let track_h = scale_px(2, dpi).max(2);
        let track_y = (rect.bottom() - pad).max(rect.y);
        let track = Rect::new(rect.x + pad, track_y, track_w, track_h);
        if let Some(pct) = state.download_progress_pct {
            fill_rect(pm, track, pal.border_eff);
            let fill_w = ((track_w as f32) * (pct.min(100) as f32 / 100.0))
                .round()
                .clamp(1.0, track_w as f32) as i32;
            fill_rect(pm, Rect::new(track.x, track.y, fill_w, track.h), theme.accent);
        } else if state.downloads_indeterminate {
            fill_rect(pm, track, pal.border_eff);
            let seg_w = ((track_w as f32) * 0.42).round().clamp(4.0, track_w as f32) as i32;
            let phase = if state.downloads_anim_phase.is_finite() {
                state.downloads_anim_phase.rem_euclid(1.0)
            } else {
                0.0
            };
            let travel = track_w + seg_w;
            let seg_x = track.x - seg_w + ((travel as f32) * phase).round() as i32;
            let seg = intersect_rect(Rect::new(seg_x, track.y, seg_w, track.h), track);
            if !seg.is_empty() {
                fill_rect(pm, seg, theme.accent);
            }
        }
        let label = if state.active_downloads_count > 9 {
            "9+".to_string()
        } else {
            state.active_downloads_count.to_string()
        };
        let badge_h = scale_px(11, dpi).max(9);
        let badge_w = if label.len() > 1 {
            scale_px(14, dpi).max(badge_h)
        } else {
            badge_h
        };
        let badge = Rect::new(
            (rect.right() - badge_w).max(rect.x),
            rect.y,
            badge_w.min(rect.w),
            badge_h.min(rect.h),
        );
        draw_rounded_rect(pm, badge, badge.h as f32 * 0.5, Some(theme.accent), None);
        text.draw_line(
            pm,
            &label,
            badge,
            7.5 * dpi,
            pal.accent_fg,
            true,
            true,
            TextAlign::Center,
            rect,
        );
    } else if state.downloads_completed_dot {
        let dot_sz = scale_px(6, dpi).max(5);
        let inset = scale_px(3, dpi);
        let dx = (rect.right() - inset - dot_sz).max(rect.x);
        let dy = rect.y + inset;
        let dot_r = Rect::new(dx, dy, dot_sz, dot_sz);
        draw_rounded_rect(
            pm,
            dot_r,
            dot_sz as f32 * 0.5,
            Some(theme.accent),
            Some((pal.surface_eff, 1.0)),
        );
    }
}

fn draw_media_hub_button(
    pm: &mut tiny_skia::PixmapMut<'_>,
    state: &ChromeRenderState<'_>,
    pal: &ChromePalette,
    dpi: f32,
    icons: &mut IconCache,
    text: &mut TextPainter,
) {
    let rect = state.layout.media_hub_btn;
    let theme = state.theme;
    let playing = state.media_hub_playing_count > 0;
    let hovered = state.hovered_target == HitTarget::MediaHub;
    let icon_sz = scale_px(14, dpi).max(1) as u32;
    draw_icon_button(
        pm,
        rect,
        IconId::MediaHub,
        icon_sz,
        hovered,
        playing,
        state.motion.hover_alpha.clamp(0.0, 1.0),
        theme,
        pal,
        theme.ctrl_radius * dpi,
        state.layout.top_bar,
        icons,
    );
    if state.media_hub_playing_count > 1 {
        let label = if state.media_hub_playing_count > 9 {
            "9+".to_string()
        } else {
            state.media_hub_playing_count.to_string()
        };
        let badge_h = scale_px(11, dpi).max(9);
        let badge_w = if label.len() > 1 {
            scale_px(14, dpi).max(badge_h)
        } else {
            badge_h
        };
        let badge = Rect::new(
            (rect.right() - badge_w).max(rect.x),
            rect.y,
            badge_w.min(rect.w),
            badge_h.min(rect.h),
        );
        draw_rounded_rect(pm, badge, badge.h as f32 * 0.5, Some(theme.accent), None);
        text.draw_line(
            pm,
            &label,
            badge,
            7.5 * dpi,
            pal.accent_fg,
            true,
            true,
            TextAlign::Center,
            rect,
        );
    } else if playing {
        let dot_sz = scale_px(6, dpi).max(5);
        let inset = scale_px(3, dpi);
        let dx = (rect.right() - inset - dot_sz).max(rect.x);
        let dy = rect.y + inset;
        let dot_r = Rect::new(dx, dy, dot_sz, dot_sz);
        draw_rounded_rect(
            pm,
            dot_r,
            dot_sz as f32 * 0.5,
            Some(theme.accent),
            Some((pal.surface_eff, 1.0)),
        );
    }
}

fn draw_passwords_button(
    pm: &mut tiny_skia::PixmapMut<'_>,
    state: &ChromeRenderState<'_>,
    pal: &ChromePalette,
    dpi: f32,
    icons: &mut IconCache,
    text: &mut TextPainter,
) {
    let rect = state.layout.passwords_btn;
    let theme = state.theme;
    let has_matches = state.password_match_count > 0;
    let hovered = state.hovered_target == HitTarget::Passwords;
    let icon_sz = scale_px(14, dpi).max(1) as u32;
    draw_icon_button(
        pm,
        rect,
        IconId::Key,
        icon_sz,
        hovered,
        has_matches,
        state.motion.hover_alpha.clamp(0.0, 1.0),
        theme,
        pal,
        theme.ctrl_radius * dpi,
        state.layout.top_bar,
        icons,
    );
    if has_matches {
        let label = if state.password_match_count > 9 {
            "9+".to_string()
        } else {
            state.password_match_count.to_string()
        };
        let badge_h = scale_px(11, dpi).max(9);
        let badge_w = if label.len() > 1 {
            scale_px(14, dpi).max(badge_h)
        } else {
            badge_h
        };
        let badge = Rect::new(
            (rect.right() - badge_w).max(rect.x),
            rect.y,
            badge_w.min(rect.w),
            badge_h.min(rect.h),
        );
        let badge_fg = pal.accent_fg;
        draw_rounded_rect(pm, badge, badge.h as f32 * 0.5, Some(theme.accent), None);
        text.draw_line(
            pm,
            &label,
            badge,
            7.5 * dpi,
            badge_fg,
            true,
            true,
            TextAlign::Center,
            rect,
        );
    }
}


fn draw_url_box(
    pm: &mut tiny_skia::PixmapMut<'_>,
    state: &ChromeRenderState<'_>,
    pal: &ChromePalette,
    dpi: f32,
    icons: &mut IconCache,
    text: &mut TextPainter,
) {
    let rect = state.layout.url_box;
    let theme = state.theme;
    let radius = theme.url_radius * dpi;
    let (fill_top, fill_bot) = pill_sheen(pal.input_bg_eff, pal, 0.045);
    let hover_a = state.motion.hover_alpha.clamp(0.0, 1.0);
    let focus_a = effective_url_focus_alpha(state);

    let hovered = state.hovered_target == HitTarget::UrlBox;
    let rest_border = if hovered {
        mix_color(pal.border_eff, pal.accent_border_eff, hover_a)
    } else {
        pal.border_eff
    };
    let rest_spec_alpha = if hovered {
        0.72 + (0.92 - 0.72) * hover_a
    } else {
        0.72
    };

    if focus_a > 0.005 {
        if pal.is_swiss {
            let stroke_w = 1.0 + ((1.5 * dpi).max(1.0) - 1.0) * focus_a;
            let inner_border = mix_color_alpha(rest_border, theme.accent, focus_a);
            draw_rounded_rect(pm, rect, radius, Some(pal.input_bg_eff), Some((inner_border, stroke_w)));
        } else {
            // Luminous 2-ring accent glass focus halo (outer soft glow + inner crisp accent border).
            let halo_pad = scale_px(2, dpi).max(1);
            let halo_rect = Rect::new(
                rect.x - halo_pad,
                rect.y - halo_pad,
                rect.w + halo_pad * 2,
                rect.h + halo_pad * 2,
            );
            let halo_stroke = (
                scale_alpha(
                    theme.accent,
                    (if pal.is_glass { 0.34 } else { 0.26 }) * focus_a,
                ),
                (2.5 * dpi).max(2.0),
            );
            draw_rounded_rect_clipped(
                pm,
                halo_rect,
                radius + halo_pad as f32,
                None,
                Some(halo_stroke),
                state.layout.top_bar,
            );
            let stroke_w = 1.0 + ((1.5 * dpi).max(1.0) - 1.0) * focus_a;
            let inner_border = mix_color_alpha(rest_border, theme.accent, focus_a);
            let inner_spec = scale_alpha(
                pal.specular_top,
                rest_spec_alpha + (0.88 - rest_spec_alpha) * focus_a,
            );
            draw_glass_pill(
                pm,
                rect,
                radius,
                fill_top,
                fill_bot,
                inner_spec,
                inner_border,
                stroke_w,
            );
        }
    } else if pal.is_swiss {
        draw_rounded_rect(pm, rect, radius, Some(pal.input_bg_eff), Some((rest_border, 1.0)));
    } else {
        draw_glass_pill(
            pm,
            rect,
            radius,
            fill_top,
            fill_bot,
            scale_alpha(pal.specular_top, rest_spec_alpha),
            rest_border,
            1.0,
        );
    }

    let sec_rect = state.layout.url_security_btn;
    if !sec_rect.is_empty()
        && !state.url_edit_active
        && state.hovered_target == HitTarget::UrlSecurity
    {
        let sec_r = (theme.ctrl_radius * dpi).min(sec_rect.h as f32 * 0.5);
        draw_rounded_rect(
            pm,
            sec_rect,
            sec_r,
            Some(scale_alpha(pal.hover_eff, hover_a)),
            None,
        );
    }

    let pad_x = scale_px(9, dpi);
    let icon_sz = scale_px(13, dpi).max(1) as u32;
    let icon_id = if state.tls_error || state.is_insecure_http {
        IconId::LockWarn
    } else if state.is_https {
        IconId::Lock
    } else {
        IconId::Globe
    };
    let icon_tint = if state.tls_error || state.is_insecure_http {
        theme.danger_fg()
    } else if state.is_https {
        theme.accent
    } else {
        theme.muted_fg
    };
    let ix = rect.x + pad_x;
    let iy = rect.y + (rect.h - icon_sz as i32) / 2;
    draw_icon(pm, icons, icon_id, icon_sz, icon_tint, ix, iy, rect, 1.0);

    let mut right_limit = rect.right() - pad_x;
    if state.is_private && rect.w >= scale_px(170, dpi) {
        let badge_w = scale_px(42, dpi);
        let badge_h = scale_px(18, dpi).min((rect.h - 6).max(1));
        let badge_rect = Rect::new(
            right_limit - badge_w,
            rect.y + (rect.h - badge_h) / 2,
            badge_w,
            badge_h,
        );
        let badge_bg = PRIVATE_BADGE_BG.opaque_over(pal.input_bg_eff);
        let badge_border = PRIVATE_BADGE_BORDER.opaque_over(pal.input_bg_eff);
        let (bt, bb) = pill_sheen(badge_bg, pal, 0.08);
        draw_glass_pill(
            pm,
            badge_rect,
            badge_h as f32 * 0.5,
            bt,
            bb,
            scale_alpha(pal.specular_top, 0.75),
            badge_border,
            1.0,
        );
        text.draw_line(
            pm,
            "Gizli",
            badge_rect,
            9.5 * dpi,
            theme.fg,
            false,
            true,
            TextAlign::Center,
            badge_rect,
        );
        right_limit = badge_rect.x - scale_px(6, dpi);
    } else if state.is_private && !state.url_edit_active && rect.w >= scale_px(90, dpi) {
        let badge_w = scale_px(22, dpi);
        let badge_h = scale_px(18, dpi).min((rect.h - 6).max(1));
        let badge_rect = Rect::new(
            right_limit - badge_w,
            rect.y + (rect.h - badge_h) / 2,
            badge_w,
            badge_h,
        );
        let badge_bg = PRIVATE_BADGE_BG.opaque_over(pal.input_bg_eff);
        let badge_border = PRIVATE_BADGE_BORDER.opaque_over(pal.input_bg_eff);
        draw_rounded_rect(
            pm,
            badge_rect,
            badge_h as f32 * 0.5,
            Some(badge_bg),
            Some((badge_border, 1.0)),
        );
        let sh_sz = scale_px(11, dpi).max(9) as u32;
        let sx = badge_rect.x + (badge_rect.w - sh_sz as i32) / 2;
        let sy = badge_rect.y + (badge_rect.h - sh_sz as i32) / 2;
        draw_icon(pm, icons, IconId::Shield, sh_sz, theme.fg, sx, sy, badge_rect, 1.0);
        right_limit = badge_rect.x - scale_px(6, dpi);
    }

    let star_rect = state.layout.url_bookmark_btn;
    if !star_rect.is_empty() {
        let star_hovered = state.hovered_target == HitTarget::UrlBookmark;
        let star_radius = (theme.ctrl_radius * dpi).min(star_rect.h as f32 * 0.5);
        if star_hovered {
            draw_rounded_rect(
                pm,
                star_rect,
                star_radius,
                Some(scale_alpha(pal.hover_eff, hover_a)),
                None,
            );
        } else if state.is_bookmarked {
            draw_rounded_rect(
                pm,
                star_rect,
                star_radius,
                Some(pal.accent_soft_eff),
                None,
            );
        }
        let star_tint = if state.is_bookmarked {
            theme.accent
        } else if star_hovered {
            mix_color(theme.muted_fg, theme.fg, hover_a)
        } else {
            theme.muted_fg
        };
        let star_icon_sz = scale_px(13, dpi).max(1) as u32;
        let sx = star_rect.x + (star_rect.w - star_icon_sz as i32) / 2;
        let sy = star_rect.y + (star_rect.h - star_icon_sz as i32) / 2;
        draw_icon(
            pm,
            icons,
            IconId::Star,
            star_icon_sz,
            star_tint,
            sx,
            sy,
            rect,
            1.0,
        );
        right_limit = right_limit.min(star_rect.x - scale_px(4, dpi));
    }

    let reader_rect = state.layout.url_reader_btn;
    if !reader_rect.is_empty() {
        let reader_hovered = state.hovered_target == HitTarget::UrlReader;
        let reader_radius = (theme.ctrl_radius * dpi).min(reader_rect.h as f32 * 0.5);
        if state.is_reader_mode {
            draw_rounded_rect(
                pm,
                reader_rect,
                reader_radius,
                Some(pal.accent_soft_eff),
                Some((pal.accent_border_eff, 1.0)),
            );
        } else if reader_hovered {
            draw_rounded_rect(
                pm,
                reader_rect,
                reader_radius,
                Some(scale_alpha(pal.hover_eff, hover_a)),
                None,
            );
        }
        let reader_tint = if state.is_reader_mode {
            theme.accent
        } else if reader_hovered {
            mix_color(theme.muted_fg, theme.fg, hover_a)
        } else {
            theme.muted_fg
        };
        let reader_icon_sz = scale_px(13, dpi).max(1) as u32;
        let rx = reader_rect.x + (reader_rect.w - reader_icon_sz as i32) / 2;
        let ry = reader_rect.y + (reader_rect.h - reader_icon_sz as i32) / 2;
        draw_icon(
            pm,
            icons,
            IconId::Reader,
            reader_icon_sz,
            reader_tint,
            rx,
            ry,
            rect,
            1.0,
        );
        right_limit = right_limit.min(reader_rect.x - scale_px(4, dpi));
    }

    // When `url_edit_active == true`, native Win32 EDIT overlays inside `url_box`;
    // skip painting `url_display` to avoid ghost text underneath the edit control.
    if !state.url_edit_active {
        let mut text_x = ix + icon_sz as i32 + scale_px(7, dpi);
        let warn_badge_label = if state.tls_error && rect.w >= scale_px(190, dpi) {
            Some(("Güvenli değil", scale_px(76, dpi)))
        } else if state.is_insecure_http && rect.w >= scale_px(180, dpi) {
            Some(("Güvensiz", scale_px(56, dpi)))
        } else {
            None
        };
        if let Some((badge_txt, badge_w)) = warn_badge_label {
            if text_x + badge_w + scale_px(32, dpi) < right_limit {
                let badge_h = scale_px(18, dpi).min((rect.h - 6).max(1));
                let badge_rect = Rect::new(
                    text_x,
                    rect.y + (rect.h - badge_h) / 2,
                    badge_w,
                    badge_h,
                );
                let danger = theme.danger_fg();
                let warn_bg = Color::rgba(danger.r, danger.g, danger.b, 0x22)
                    .opaque_over(pal.input_bg_eff);
                let warn_border = Color::rgba(danger.r, danger.g, danger.b, 0x70)
                    .opaque_over(pal.input_bg_eff);
                draw_rounded_rect(
                    pm,
                    badge_rect,
                    badge_h as f32 * 0.5,
                    Some(warn_bg),
                    Some((warn_border, 1.0)),
                );
                text.draw_line(
                    pm,
                    badge_txt,
                    badge_rect,
                    9.0 * dpi,
                    danger,
                    false,
                    true,
                    TextAlign::Center,
                    badge_rect,
                );
                text_x = badge_rect.right() + scale_px(6, dpi);
            }
        }
        let text_w = (right_limit - text_x).max(0);
        if text_w > 0 {
            let text_rect = Rect::new(text_x, rect.y, text_w, rect.h);
            let url_fg = if state.url_display == URL_PLACEHOLDER_DISPLAY {
                theme.muted_fg
            } else {
                theme.fg
            };
            text.draw_line(
                pm,
                state.url_display,
                text_rect,
                12.0 * dpi,
                url_fg,
                pal.is_swiss,
                false,
                TextAlign::Left,
                text_rect,
            );
        }
    }
}

fn draw_shield_pill(
    pm: &mut tiny_skia::PixmapMut<'_>,
    state: &ChromeRenderState<'_>,
    pal: &ChromePalette,
    dpi: f32,
    icons: &mut IconCache,
    text: &mut TextPainter,
) {
    let rect = state.layout.shield_btn;
    let theme = state.theme;
    let active = state.adblock_enabled && !state.adblock_paused_on_site;
    let hovered = state.hovered_target == HitTarget::Shield;
    let hover_a = state.motion.hover_alpha.clamp(0.0, 1.0);
    let (fill, border, icon_tint, text_color) = if active {
        (
            pal.accent_soft_eff,
            pal.accent_border_eff,
            theme.accent,
            theme.fg,
        )
    } else {
        (
            if hovered {
                mix_color(pal.input_bg_eff, pal.hover_eff, hover_a)
            } else {
                pal.input_bg_eff
            },
            pal.border_eff,
            theme.muted_fg,
            theme.muted_fg,
        )
    };
    let (fill_top, fill_bot) = pill_sheen(
        fill,
        pal,
        if active {
            0.09
        } else if hovered {
            0.045 + 0.025 * hover_a
        } else {
            0.045
        },
    );
    let spec = scale_alpha(
        pal.specular_top,
        if active {
            1.0
        } else if hovered {
            0.60 + 0.20 * hover_a
        } else {
            0.60
        },
    );
    draw_glass_pill(
        pm,
        rect,
        theme.ctrl_radius * dpi,
        fill_top,
        fill_bot,
        spec,
        border,
        1.0,
    );

    let icon_sz = scale_px(13, dpi).max(1) as u32;
    let pad_x = scale_px(5, dpi);
    let ix = rect.x + pad_x;
    let iy = rect.y + (rect.h - icon_sz as i32) / 2;
    draw_icon(pm, icons, IconId::Shield, icon_sz, icon_tint, ix, iy, rect, 1.0);

    let count_text = if active {
        format_shield_count(state.shield_count)
    } else {
        "-".to_string()
    };
    let tx = ix + icon_sz as i32 + scale_px(3, dpi);
    let tw = (rect.right() - pad_x - tx).max(0);
    if tw > 0 {
        let count_rect = Rect::new(tx, rect.y, tw, rect.h);
        text.draw_line(
            pm,
            &count_text,
            count_rect,
            10.0 * dpi,
            text_color,
            true,
            true,
            TextAlign::Center,
            rect,
        );
    }
}


pub(super) fn format_shield_count(count: u32) -> String {
    if count >= 10_000_000 {
        "9M+".to_string()
    } else if count >= 1_000_000 {
        format!("{}M", count / 1_000_000)
    } else if count >= 10_000 {
        format!("{}k", count / 1_000)
    } else if count >= 1_000 {
        format!("{}.{}k", count / 1_000, (count % 1_000) / 100)
    } else {
        count.to_string()
    }
}


#[cfg(test)]
mod tests;
