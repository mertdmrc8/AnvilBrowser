use std::collections::HashMap;
use std::sync::OnceLock;

use cosmic_text::{
    Align, Attrs, Buffer, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics, Shaping,
    SwashCache, SwashContent, Weight, Wrap,
};

use crate::config::HOME_PAGE_URL;
use crate::session::{
    NavHistory, SplitPane, TabId, TabLifecycleState, TabState, Workspace, WorkspaceId,
};
use crate::theme::{Color, ThemeTokens};
use crate::ui::anim::ChromeMotionSnapshot;
use crate::ui::icons::{IconCache, IconId};
use crate::ui::layout::{
    scale_px, ChromeLayout, HitTarget, Rect, NEW_TAB_HEIGHT_LOGICAL, TAB_ROW_HEIGHT_LOGICAL,
    TOP_TAB_HEIGHT_LOGICAL,
};

const WIN_CLOSE_HOVER_RED: Color = Color::hex(0xEF4444);
const WIN_CLOSE_HOVER_FG: Color = Color::hex(0xFFFFFF);
const PRIVATE_BADGE_BG: Color = Color::rgba(0x8B, 0x5C, 0xF6, 0x26);
const PRIVATE_BADGE_BORDER: Color = Color::rgba(0x8B, 0x5C, 0xF6, 0x80);
const SLEEP_OPACITY: f32 = 0.50;
const ROUNDED_CORNER_KAPPA: f32 = 0.552_284_8;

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
    pub workspaces: &'a [Workspace],
    pub active_workspace_id: WorkspaceId,
    pub active_tab_id: TabId,
    pub tab_favicons: &'a HashMap<TabId, tiny_skia::Pixmap>,
    pub split_focused_pane: Option<SplitPane>,
    pub url_display: &'a str,
    pub url_edit_active: bool,
    pub is_https: bool,
    pub shield_count: u32,
    pub password_match_count: usize,
    pub adblock_paused_on_site: bool,
    pub adblock_enabled: bool,
    pub ram_mb: u64,
    pub hovered_target: HitTarget,
    pub sidebar_expanded: bool,
    pub is_private: bool,
    pub motion: ChromeMotionSnapshot,
}

fn sample_tabs() -> &'static [TabState] {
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
            },
        ]
    })
}

fn sample_workspaces() -> &'static [Workspace] {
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
            },
            Workspace {
                id: 2,
                name: "Video / Flow".to_string(),
                badge: "VF".to_string(),
                tabs: Vec::new(),
                active_tab: 2,
                split: None,
            },
            Workspace {
                id: 3,
                name: "Oyun".to_string(),
                badge: "OY".to_string(),
                tabs: Vec::new(),
                active_tab: 3,
                split: None,
            },
        ]
    })
}

fn empty_favicons() -> &'static HashMap<TabId, tiny_skia::Pixmap> {
    static EMPTY: OnceLock<HashMap<TabId, tiny_skia::Pixmap>> = OnceLock::new();
    EMPTY.get_or_init(HashMap::new)
}

/// Decodes PNG favicon bytes with strict `image::Limits` (`512x512`, `4 MiB` alloc)
/// and smoothly resizes into a centered `target_px x target_px` premultiplied-RGBA pixmap.
pub fn decode_favicon_pixmap(png_bytes: &[u8], target_px: u32) -> Option<tiny_skia::Pixmap> {
    if png_bytes.is_empty() || target_px == 0 {
        return None;
    }
    let target = target_px.clamp(1, 128);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(512);
    limits.max_image_height = Some(512);
    limits.max_alloc = Some(4 * 1024 * 1024);

    let mut reader = image::ImageReader::new(std::io::Cursor::new(png_bytes));
    reader.set_format(image::ImageFormat::Png);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    if img.width() == 0 || img.height() == 0 {
        return None;
    }

    let resized = if img.width() != target || img.height() != target {
        img.resize(target, target, image::imageops::FilterType::CatmullRom)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    let mut pixmap = tiny_skia::Pixmap::new(target, target)?;
    let dst_w = target as usize;
    let src_w = rgba.width() as usize;
    let src_h = rgba.height() as usize;
    let off_x = (target.saturating_sub(rgba.width()) / 2) as usize;
    let off_y = (target.saturating_sub(rgba.height()) / 2) as usize;
    let dst_data = pixmap.data_mut();

    for sy in 0..src_h {
        for sx in 0..src_w {
            let px = rgba.get_pixel(sx as u32, sy as u32).0;
            let a = px[3] as u32;
            if a == 0 {
                continue;
            }
            let di = ((off_y + sy) * dst_w + (off_x + sx)) * 4;
            dst_data[di] = ((px[0] as u32 * a + 127) / 255) as u8;
            dst_data[di + 1] = ((px[1] as u32 * a + 127) / 255) as u8;
            dst_data[di + 2] = ((px[2] as u32 * a + 127) / 255) as u8;
            dst_data[di + 3] = px[3];
        }
    }

    Some(pixmap)
}

impl<'a> ChromeRenderState<'a> {
    pub fn sample(theme: &'a ThemeTokens, layout: &'a ChromeLayout) -> ChromeRenderState<'a> {
        ChromeRenderState {
            theme,
            layout,
            dpi_scale: 1.0,
            tabs: sample_tabs(),
            workspaces: sample_workspaces(),
            active_workspace_id: 1,
            active_tab_id: 1,
            tab_favicons: empty_favicons(),
            split_focused_pane: layout.secondary_webview.map(|_| SplitPane::Left),
            url_display: "https://example.com/istanbul/şekerleme",
            url_edit_active: false,
            is_https: true,
            shield_count: 42,
            password_match_count: 0,
            adblock_paused_on_site: false,
            adblock_enabled: true,
            ram_mb: 184,
            hovered_target: HitTarget::None,
            sidebar_expanded: layout.left_rail.w > 80,
            is_private: false,
            motion: ChromeMotionSnapshot::default(),
        }
    }
}

struct TextPainter {
    font_system: FontSystem,
    swash_cache: SwashCache,
    buffer: Buffer,
    ui_family_name: Option<&'static str>,
    mono_family_name: Option<&'static str>,
}

impl TextPainter {
    fn new() -> Self {
        let mut font_system = FontSystem::new();
        let ui_family_name = pick_font_family(&font_system, &["Inter", "Segoe UI"]);
        let mono_family_name = pick_font_family(&font_system, &["JetBrains Mono", "Consolas"]);
        let buffer = Buffer::new(&mut font_system, Metrics::new(12.0, 15.0));
        Self {
            font_system,
            swash_cache: SwashCache::new(),
            buffer,
            ui_family_name,
            mono_family_name,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_line(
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
        if text.is_empty() || rect.is_empty() || clip.is_empty() || color.a == 0 {
            return;
        }
        let pm_rect = Rect::new(0, 0, pixmap.width() as i32, pixmap.height() as i32);
        let eff_clip = intersect_rect(intersect_rect(rect, clip), pm_rect);
        if eff_clip.is_empty() {
            return;
        }

        let font_size = if font_size_px.is_finite() {
            font_size_px.clamp(6.0, 256.0)
        } else {
            12.0
        };
        let line_height = (font_size * 1.25).max(8.0);
        let family = if monospace {
            self.mono_family_name
                .map_or(Family::Monospace, Family::Name)
        } else {
            self.ui_family_name.map_or(Family::SansSerif, Family::Name)
        };
        let weight = if bold { Weight::SEMIBOLD } else { Weight::NORMAL };
        let attrs = Attrs::new().family(family).weight(weight);

        self.buffer
            .set_metrics(Metrics::new(font_size, line_height));
        self.buffer.set_wrap(Wrap::None);
        self.buffer
            .set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)));
        self.buffer
            .set_size(Some(rect.w as f32), Some(line_height + 2.0));
        self.buffer
            .set_text(text, &attrs, Shaping::Advanced, Some(Align::Left));
        self.buffer.shape_until_scroll(&mut self.font_system, false);

        let pm_w = pixmap.width() as i32;
        let data = pixmap.data_mut();

        if let Some(run) = self.buffer.layout_runs().next() {
            let origin_x = match align {
                TextAlign::Left => rect.x as f32,
                TextAlign::Center => rect.x as f32 + (rect.w as f32 - run.line_w) * 0.5,
                TextAlign::Right => rect.right() as f32 - run.line_w,
            };
            let line_top = rect.y as f32 + (rect.h as f32 - run.line_height) * 0.5;
            let baseline_y = line_top + run.line_y;

            for glyph in run.glyphs {
                let phys = glyph.physical((origin_x, baseline_y), 1.0);
                let Some(image) = self
                    .swash_cache
                    .get_image(&mut self.font_system, phys.cache_key)
                    .as_ref()
                else {
                    continue;
                };
                let gx = phys.x + image.placement.left;
                let gy = phys.y - image.placement.top;
                let gw = image.placement.width as i32;
                let gh = image.placement.height as i32;
                if gw <= 0 || gh <= 0 {
                    continue;
                }

                match image.content {
                    SwashContent::Mask => {
                        blend_mask_glyph(data, pm_w, gx, gy, gw, gh, &image.data, color, eff_clip);
                    }
                    SwashContent::Color => {
                        let premultiplied = is_color_outline_source(&image.source);
                        blend_color_glyph(
                            data,
                            pm_w,
                            gx,
                            gy,
                            gw,
                            gh,
                            &image.data,
                            color.a,
                            premultiplied,
                            eff_clip,
                        );
                    }
                    SwashContent::SubpixelMask => {
                        // Treat 4-byte RGBA subpixel mask conservatively as average coverage.
                        blend_subpixel_glyph(
                            data,
                            pm_w,
                            gx,
                            gy,
                            gw,
                            gh,
                            &image.data,
                            color,
                            eff_clip,
                        );
                    }
                }
            }
        }
    }
}

fn pick_font_family(font_system: &FontSystem, candidates: &[&'static str]) -> Option<&'static str> {
    for &candidate in candidates {
        let found = font_system.db().faces().any(|face| {
            face.families
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(candidate))
        });
        if found {
            return Some(candidate);
        }
    }
    None
}

pub struct ChromeRenderer {
    pixmap: Option<tiny_skia::Pixmap>,
    bgra_buf: Vec<u8>,
    icons: IconCache,
    text: TextPainter,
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
            text: TextPainter::new(),
        }
    }

    /// Renders the browser chrome into a persistent top-down Win32 BGRA (`[B, G, R, A]`) buffer.
    ///
    /// Returns `&[]` safely when `width == 0 || height == 0`.
    pub fn render_to_bgra(
        &mut self,
        width: u32,
        height: u32,
        state: &ChromeRenderState<'_>,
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
            .is_none_or(|pm| pm.width() != width || pm.height() != height);
        if needs_realloc {
            let Some(new_pm) = tiny_skia::Pixmap::new(width, height) else {
                return &[];
            };
            self.pixmap = Some(new_pm);
        }
        if self.bgra_buf.len() != byte_len {
            self.bgra_buf.resize(byte_len, 0);
        }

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

        // Mica Backdrop Contrast Invariant: paint opaque theme.bg across the entire frame first
        // before compositing surface, input_bg, tab_active, or hover layers.
        let fallback_backdrop = if theme.is_dark {
            Color::hex(0x000000)
        } else {
            Color::hex(0xFFFFFF)
        };
        let base_bg = theme.bg.opaque_over(fallback_backdrop);
        pm.fill(to_skia_color(base_bg));

        let surface_eff = theme.surface.opaque_over(base_bg);
        let border_eff = theme.border.opaque_over(surface_eff);
        let hover_eff = theme.hover.opaque_over(surface_eff);
        let tab_active_eff = theme.tab_active.opaque_over(surface_eff);
        let accent_soft_eff = theme.accent_soft.opaque_over(surface_eff);
        let accent_border_eff = theme.accent_border.opaque_over(surface_eff);
        let input_bg_eff = theme.input_bg.opaque_over(base_bg);
        let (bar_bg_top, bar_bg_bot, rail_bg_top, rail_bg_bot) =
            compute_chrome_surfaces(theme, base_bg, surface_eff);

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
            is_dark: theme.is_dark,
            accent: theme.accent,
            accent_fg: theme.accent_fg(),
        };

        draw_canvas_frame(&mut pm, state, &palette, dpi);

        if layout.is_top_tabs && !layout.top_tab_strip.is_empty() {
            draw_top_tab_strip(
                &mut pm,
                state,
                &palette,
                dpi,
                &mut self.icons,
                &mut self.text,
            );
        }
        if !layout.top_bar.is_empty() {
            draw_top_bar(
                &mut pm,
                state,
                &palette,
                dpi,
                &mut self.icons,
                &mut self.text,
            );
        }
        if !layout.left_rail.is_empty() {
            draw_left_rail(
                &mut pm,
                state,
                &palette,
                dpi,
                &mut self.icons,
                &mut self.text,
            );
        }

        copy_rgba_to_bgra(pixmap.data(), &mut self.bgra_buf);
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
        self.text
            .draw_line(pixmap, text, rect, font_size_px, color, monospace, bold, align, clip);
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

struct ChromePalette {
    base_bg: Color,
    surface_eff: Color,
    border_eff: Color,
    hover_eff: Color,
    tab_active_eff: Color,
    accent_soft_eff: Color,
    accent_border_eff: Color,
    input_bg_eff: Color,
    bar_bg_top: Color,
    bar_bg_bot: Color,
    rail_bg_top: Color,
    rail_bg_bot: Color,
    specular_top: Color,
    ambient_glow: Color,
    secondary_glow: Color,
    is_glass: bool,
    is_dark: bool,
    accent: Color,
    accent_fg: Color,
}

fn compute_chrome_surfaces(
    theme: &ThemeTokens,
    base_bg: Color,
    surface_eff: Color,
) -> (Color, Color, Color, Color) {
    use crate::theme::ThemeId;
    if !theme.uses_mica {
        return (surface_eff, surface_eff, surface_eff, surface_eff);
    }
    let (bar_base, rail_base) = match theme.id {
        ThemeId::LiquidGlass => (
            Color::rgba(16, 19, 25, 228).opaque_over(base_bg),
            Color::rgba(12, 14, 19, 232).opaque_over(base_bg),
        ),
        ThemeId::AuroraGlass => (
            Color::rgba(9, 23, 28, 226).opaque_over(base_bg),
            Color::rgba(7, 18, 22, 232).opaque_over(base_bg),
        ),
        ThemeId::FrostedGlass => (
            Color::rgba(244, 247, 251, 228).opaque_over(base_bg),
            Color::rgba(236, 241, 247, 235).opaque_over(base_bg),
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

fn mix_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    let ch = |x: u8, y: u8| -> u8 {
        (x as f32 * inv + y as f32 * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color::rgba(ch(a.r, b.r), ch(a.g, b.g), ch(a.b, b.b), 0xFF)
}

fn scale_alpha(c: Color, factor: f32) -> Color {
    let a = ((c.a as f32 * factor).round()).clamp(0.0, 255.0) as u8;
    Color::rgba(c.r, c.g, c.b, a)
}

fn effective_url_focus_alpha(state: &ChromeRenderState<'_>) -> f32 {
    if state.url_edit_active && state.motion.url_focus_alpha <= 0.001 {
        1.0
    } else {
        state.motion.url_focus_alpha.clamp(0.0, 1.0)
    }
}

fn mix_color_alpha(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    let ch = |x: u8, y: u8| -> u8 {
        (x as f32 * inv + y as f32 * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color::rgba(ch(a.r, b.r), ch(a.g, b.g), ch(a.b, b.b), ch(a.a, b.a))
}

fn pill_sheen(base: Color, pal: &ChromePalette, lift: f32) -> (Color, Color) {
    if !pal.is_glass {
        return (base, base);
    }
    let white = Color::hex(0xFFFFFF);
    let black = Color::hex(0x000000);
    if pal.is_dark {
        (
            mix_color(base, white, lift),
            mix_color(base, black, lift * 0.65),
        )
    } else {
        (
            mix_color(base, white, lift * 2.2),
            mix_color(base, black, lift * 0.25),
        )
    }
}

fn is_split_active(layout: &ChromeLayout) -> bool {
    layout.secondary_webview.is_some_and(|r| !r.is_empty())
}

fn draw_canvas_frame(
    pm: &mut tiny_skia::PixmapMut<'_>,
    state: &ChromeRenderState<'_>,
    pal: &ChromePalette,
    dpi: f32,
) {
    let layout = state.layout;
    let theme = state.theme;
    let in_chrome = !layout.top_bar.is_empty()
        || !layout.left_rail.is_empty()
        || !layout.top_tab_strip.is_empty();

    if in_chrome && !layout.canvas_outer.is_empty() {
        fill_rect(pm, layout.canvas_outer, pal.surface_eff);
    }

    let split_active = is_split_active(layout);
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
                in_chrome,
                dpi,
            );
        }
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
fn draw_viewport_frame(
    pm: &mut tiny_skia::PixmapMut<'_>,
    viewport: Rect,
    canvas_outer: Rect,
    radius: f32,
    pal: &ChromePalette,
    accent: Color,
    is_focused_split: bool,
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
        draw_rounded_rect(pm, outer, radius + 1.0, None, Some((border_color, 1.0)));
    }

    if is_focused_split {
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
        fill_radial_glow(
            pm,
            top,
            top.x as f32 + top.w as f32 * 0.16,
            top.y as f32 - 4.0,
            glow_r,
            scale_alpha(pal.ambient_glow, 0.55),
        );
        fill_radial_glow(
            pm,
            top,
            top.x as f32 + top.w as f32 * 0.58,
            top.y as f32 - 6.0,
            glow_r * 0.85,
            scale_alpha(pal.secondary_glow, 0.45),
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
    let sep = Rect::new(top.x, top.bottom() - 1, top.w, 1);
    fill_rect(pm, sep, pal.border_eff);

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
    draw_icon_button(
        pm,
        layout.back_btn,
        IconId::Back,
        icon_sz,
        state.hovered_target == HitTarget::Back,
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
        layout.forward_btn,
        IconId::Forward,
        icon_sz,
        state.hovered_target == HitTarget::Forward,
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
        layout.reload_btn,
        IconId::Reload,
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

    // Password vault key button (with subtle accent highlight & match badge when matches > 0).
    if !layout.passwords_btn.is_empty() {
        draw_passwords_button(pm, state, pal, dpi, icons, text);
    }

    // Workspace icon buttons in Row 2 when using classic top tabs.
    if layout.is_top_tabs {
        for &(ws_id, ws_rect) in &layout.workspace_rects {
            if ws_rect.is_empty() {
                continue;
            }
            let is_active = ws_id == state.active_workspace_id;
            let is_hovered = state.hovered_target == HitTarget::Workspace(ws_id);
            let (fill, border, icon_tint) = if is_active {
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
            let (fill_top, fill_bot) = pill_sheen(fill, pal, if is_active { 0.09 } else { 0.05 });
            let spec = scale_alpha(
                pal.specular_top,
                if is_active {
                    1.0
                } else if is_hovered {
                    0.45 + (0.78 - 0.45) * hover_a
                } else {
                    0.45
                },
            );
            draw_glass_pill(pm, ws_rect, ctrl_r, fill_top, fill_bot, spec, border, 1.0);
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
            IconId::WinMax,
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
            (rect.right() - badge_w + 1).max(rect.x),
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

fn draw_top_tab_strip(
    pm: &mut tiny_skia::PixmapMut<'_>,
    state: &ChromeRenderState<'_>,
    pal: &ChromePalette,
    dpi: f32,
    icons: &mut IconCache,
    text: &mut TextPainter,
) {
    let layout = state.layout;
    let theme = state.theme;
    let strip = layout.top_tab_strip;
    let ctrl_r = theme.ctrl_radius * dpi;

    if pal.is_glass {
        fill_rect_linear_v(pm, strip, pal.bar_bg_top, pal.bar_bg_bot);
        let glow_r = (strip.w as f32 * 0.40).max(160.0);
        fill_radial_glow(
            pm,
            strip,
            strip.x as f32 + strip.w as f32 * 0.14,
            strip.y as f32 - 2.0,
            glow_r,
            scale_alpha(pal.ambient_glow, 0.58),
        );
        fill_radial_glow(
            pm,
            strip,
            strip.x as f32 + strip.w as f32 * 0.52,
            strip.y as f32 - 6.0,
            glow_r * 0.80,
            scale_alpha(pal.secondary_glow, 0.42),
        );
        draw_hline_clipped(
            pm,
            strip.x,
            strip.right(),
            strip.y,
            scale_alpha(pal.specular_top, 0.58),
            strip,
        );
    } else {
        fill_rect(pm, strip, pal.base_bg);
    }
    let sep = Rect::new(strip.x, strip.bottom() - 1, strip.w, 1);
    fill_rect(pm, sep, pal.border_eff);

    let split_active = is_split_active(layout);
    let hover_a = state.motion.hover_alpha.clamp(0.0, 1.0);
    let gliding_indicator_x = state.motion.active_tab_indicator_pos;
    let clip = layout.tab_list_clip;
    if !clip.is_empty() {
        let icon_sz = scale_px(14, dpi).max(1) as u32;
        let close_icon_sz = scale_px(11, dpi).max(1) as u32;
        let full_tab_h = scale_px(TOP_TAB_HEIGHT_LOGICAL, dpi).max(1);
        let full_close_sz = scale_px(16, dpi).max(1);
        let full_tab_w = scale_px(116, dpi).max(1);

        let mut inferred_tab_w = full_tab_w;
        for &(_, tr, _) in &layout.tab_rects {
            if tr.w > inferred_tab_w {
                inferred_tab_w = tr.w;
            }
        }

        let mut primary_indicator_meta: Option<(i32, i32)> = None;

        for &(tab_id, raw_tab_rect, raw_close_rect) in &layout.tab_rects {
            let tab_rect = intersect_rect(raw_tab_rect, clip);
            if tab_rect.is_empty() {
                continue;
            }
            let unclipped_tab = unclipped_col_rect(tab_rect, clip, inferred_tab_w, full_tab_h);
            let close_rect = intersect_rect(raw_close_rect, tab_rect);
            let tab = state.tabs.iter().find(|t| t.id == tab_id);
            let lifecycle = tab.map_or(TabLifecycleState::BackgroundLive, |t| t.lifecycle);
            let is_sleeping = lifecycle == TabLifecycleState::Sleeping;
            let is_primary_active = tab_id == state.active_tab_id;
            let is_visible_in_split = split_active && lifecycle == TabLifecycleState::Active;
            let is_active = is_primary_active || is_visible_in_split;
            let is_close_hovered = state.hovered_target == HitTarget::TabClose(tab_id);
            let is_hovered =
                state.hovered_target == HitTarget::Tab(tab_id) || is_close_hovered;

            if is_active {
                let border = if is_primary_active {
                    pal.accent_border_eff
                } else {
                    pal.border_eff
                };
                let active_base = if pal.is_glass {
                    pal.tab_active_eff
                } else {
                    pal.surface_eff
                };
                let (fill_top, fill_bot) = pill_sheen(active_base, pal, 0.09);
                draw_glass_pill_clipped(
                    pm,
                    unclipped_tab,
                    ctrl_r,
                    fill_top,
                    fill_bot,
                    pal.specular_top,
                    border,
                    1.0,
                    clip,
                );
                let bar_h = scale_px(2, dpi).max(2);
                let inset = scale_px(8, dpi).min(unclipped_tab.w / 4);
                let bar_w = (unclipped_tab.w - 2 * inset).max(0);
                if is_primary_active && gliding_indicator_x.is_some() {
                    primary_indicator_meta = Some((unclipped_tab.y + 1, bar_w));
                } else if bar_w > 0 {
                    let accent_bar = Rect::new(
                        unclipped_tab.x + inset,
                        unclipped_tab.y + 1,
                        bar_w,
                        bar_h,
                    );
                    if pal.is_glass && is_primary_active {
                        let glow_bar = Rect::new(
                            accent_bar.x - 1,
                            accent_bar.y,
                            accent_bar.w + 2,
                            accent_bar.h + scale_px(2, dpi).max(2),
                        );
                        draw_rounded_rect_clipped(
                            pm,
                            glow_bar,
                            glow_bar.h as f32 * 0.5,
                            Some(scale_alpha(pal.accent, 0.28)),
                            None,
                            clip,
                        );
                    }
                    draw_rounded_rect_clipped(
                        pm,
                        accent_bar,
                        bar_h as f32 * 0.5,
                        Some(theme.accent),
                        None,
                        clip,
                    );
                }
            } else if is_hovered {
                let (fill_top, fill_bot) = pill_sheen(pal.hover_eff, pal, 0.06);
                let spec = scale_alpha(pal.specular_top, 0.72 * hover_a);
                if pal.is_glass {
                    draw_glass_pill_clipped(
                        pm,
                        unclipped_tab,
                        ctrl_r,
                        scale_alpha(fill_top, hover_a),
                        scale_alpha(fill_bot, hover_a),
                        spec,
                        scale_alpha(pal.border_eff, hover_a),
                        1.0,
                        clip,
                    );
                } else {
                    draw_rounded_rect_clipped(
                        pm,
                        unclipped_tab,
                        ctrl_r,
                        Some(scale_alpha(pal.hover_eff, hover_a)),
                        None,
                        clip,
                    );
                }
            }

            let is_home_tab = tab.is_some_and(|t| t.url.eq_ignore_ascii_case(HOME_PAGE_URL));
            let favicon = if is_home_tab {
                None
            } else {
                state.tab_favicons.get(&tab_id)
            };
            let fallback_icon = if is_home_tab {
                IconId::Home
            } else if is_sleeping {
                IconId::Sleep
            } else {
                IconId::Globe
            };
            let icon_tint = if is_active {
                theme.fg
            } else {
                theme.muted_fg
            };
            let opacity = if is_sleeping { SLEEP_OPACITY } else { 1.0 };
            let pad_x = scale_px(8, dpi);
            let ix = unclipped_tab.x + pad_x;
            let iy = unclipped_tab.y + (unclipped_tab.h - icon_sz as i32) / 2;
            if let Some(fav_pm) = favicon {
                blit_favicon_clipped(pm, fav_pm, ix, iy, icon_sz, clip, opacity);
            } else {
                draw_icon(pm, icons, fallback_icon, icon_sz, icon_tint, ix, iy, clip, opacity);
            }

            let show_audio = tab.is_some_and(|t| t.playing_audio);
            let show_pinned = tab.is_some_and(|t| t.pinned);
            if show_audio || show_pinned {
                let dot_sz = scale_px(if show_audio { 6 } else { 5 }, dpi).max(4);
                let ring_pad = scale_px(1, dpi).max(1);
                let outer_sz = dot_sz + ring_pad * 2;
                let dot_x = ix + icon_sz as i32 - dot_sz + scale_px(2, dpi);
                let dot_y = iy + icon_sz as i32 - dot_sz + scale_px(2, dpi);
                let row_bg = if is_active {
                    pal.surface_eff
                } else if is_hovered {
                    pal.hover_eff
                } else {
                    pal.base_bg
                };
                let ring_rect =
                    Rect::new(dot_x - ring_pad, dot_y - ring_pad, outer_sz, outer_sz);
                draw_rounded_rect_clipped(
                    pm,
                    ring_rect,
                    outer_sz as f32 * 0.5,
                    Some(row_bg),
                    None,
                    clip,
                );
                let dot_rect = Rect::new(dot_x, dot_y, dot_sz, dot_sz);
                draw_rounded_rect_clipped(
                    pm,
                    dot_rect,
                    dot_sz as f32 * 0.5,
                    Some(theme.accent),
                    None,
                    clip,
                );
            }

            let show_close =
                !close_rect.is_empty() && (is_primary_active || is_hovered || is_close_hovered);
            let unclipped_close = Rect::new(
                unclipped_tab.right() - scale_px(6, dpi) - full_close_sz,
                unclipped_tab.y + (unclipped_tab.h - full_close_sz) / 2,
                full_close_sz,
                full_close_sz,
            );
            let title_right = if show_close {
                unclipped_close.x - scale_px(4, dpi)
            } else {
                unclipped_tab.right() - scale_px(8, dpi)
            };
            let title_x = ix + icon_sz as i32 + scale_px(6, dpi);
            let title_w = (title_right - title_x).max(0);
            if title_w > 0 {
                let title = tab.map_or("", |t| t.title.as_str());
                let base_fg = if is_active { theme.fg } else { theme.muted_fg };
                let text_color = if is_sleeping {
                    Color::rgba(base_fg.r, base_fg.g, base_fg.b, 0x80).opaque_over(pal.base_bg)
                } else {
                    base_fg
                };
                let title_rect = Rect::new(title_x, unclipped_tab.y, title_w, unclipped_tab.h);
                text.draw_line(
                    pm,
                    title,
                    title_rect,
                    11.5 * dpi,
                    text_color,
                    false,
                    is_primary_active,
                    TextAlign::Left,
                    clip,
                );
            }

            if show_close {
                if is_close_hovered {
                    draw_rounded_rect_clipped(
                        pm,
                        unclipped_close,
                        4.0 * dpi,
                        Some(scale_alpha(pal.hover_eff, hover_a)),
                        None,
                        clip,
                    );
                }
                let cx = unclipped_close.x + (unclipped_close.w - close_icon_sz as i32) / 2;
                let cy = unclipped_close.y + (unclipped_close.h - close_icon_sz as i32) / 2;
                let close_tint = if is_close_hovered {
                    mix_color(theme.muted_fg, theme.fg, hover_a)
                } else {
                    theme.muted_fg
                };
                draw_icon(
                    pm,
                    icons,
                    IconId::Close,
                    close_icon_sz,
                    close_tint,
                    cx,
                    cy,
                    clip,
                    1.0,
                );
            }
        }

        if let (Some(ind_cx), Some((bar_y, bar_w))) =
            (gliding_indicator_x, primary_indicator_meta)
        {
            if bar_w > 0 {
                let bar_h = scale_px(2, dpi).max(2);
                let min_x = clip.x;
                let max_x = (clip.right() - bar_w).max(min_x);
                let bar_x = (ind_cx.round() as i32 - bar_w / 2).clamp(min_x, max_x);
                let accent_bar = Rect::new(bar_x, bar_y, bar_w.min(clip.w), bar_h);
                if pal.is_glass {
                    let glow_bar = Rect::new(
                        accent_bar.x - 1,
                        accent_bar.y,
                        accent_bar.w + 2,
                        accent_bar.h + scale_px(2, dpi).max(2),
                    );
                    draw_rounded_rect_clipped(
                        pm,
                        glow_bar,
                        glow_bar.h as f32 * 0.5,
                        Some(scale_alpha(pal.accent, 0.28)),
                        None,
                        clip,
                    );
                }
                draw_rounded_rect_clipped(
                    pm,
                    accent_bar,
                    bar_h as f32 * 0.5,
                    Some(theme.accent),
                    None,
                    clip,
                );
            }
        }
    }

    // New tab (+) button right after last tab (or pinned at right edge of clip when overflowing).
    let plus_icon_sz = scale_px(14, dpi).max(1) as u32;
    draw_icon_button(
        pm,
        layout.new_tab_btn,
        IconId::Plus,
        plus_icon_sz,
        state.hovered_target == HitTarget::NewTab,
        false,
        hover_a,
        theme,
        pal,
        ctrl_r,
        strip,
        icons,
    );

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
        strip,
        icons,
    );
    draw_window_button(
        pm,
        layout.win_max_btn,
        IconId::WinMax,
        win_icon_sz,
        state.hovered_target == HitTarget::WinMax,
        false,
        hover_a,
        theme,
        pal,
        strip,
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
        strip,
        icons,
    );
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

    let pad_x = scale_px(9, dpi);
    let icon_sz = scale_px(13, dpi).max(1) as u32;
    let icon_id = if state.is_https {
        IconId::Lock
    } else {
        IconId::Globe
    };
    let icon_tint = if state.is_https {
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
    }

    // When `url_edit_active == true`, native Win32 EDIT overlays inside `url_box`;
    // skip painting `url_display` to avoid ghost text underneath the edit control.
    if !state.url_edit_active {
        let text_x = ix + icon_sz as i32 + scale_px(7, dpi);
        let text_w = (right_limit - text_x).max(0);
        if text_w > 0 {
            let text_rect = Rect::new(text_x, rect.y, text_w, rect.h);
            text.draw_line(
                pm,
                state.url_display,
                text_rect,
                12.0 * dpi,
                theme.fg,
                false,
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

fn draw_left_rail(
    pm: &mut tiny_skia::PixmapMut<'_>,
    state: &ChromeRenderState<'_>,
    pal: &ChromePalette,
    dpi: f32,
    icons: &mut IconCache,
    text: &mut TextPainter,
) {
    let layout = state.layout;
    let theme = state.theme;
    let rail = layout.left_rail;
    let ctrl_r = theme.ctrl_radius * dpi;

    if pal.is_glass {
        fill_rect_linear_v(pm, rail, pal.rail_bg_top, pal.rail_bg_bot);
        let top_glow_r = (rail.w as f32 * 2.2).max(140.0);
        fill_radial_glow(
            pm,
            rail,
            rail.x as f32 + rail.w as f32 * 0.35,
            rail.y as f32 + 28.0,
            top_glow_r,
            scale_alpha(pal.ambient_glow, 0.48),
        );
        fill_radial_glow(
            pm,
            rail,
            rail.x as f32 + rail.w as f32 * 0.55,
            rail.bottom() as f32 - 36.0,
            top_glow_r * 0.85,
            scale_alpha(pal.secondary_glow, 0.38),
        );
    } else {
        fill_rect(pm, rail, pal.surface_eff);
    }
    let sep = Rect::new(rail.right() - 1, rail.y, 1, rail.h);
    fill_rect(pm, sep, pal.border_eff);

    // Strictly clip all tab rows and NewTab button inside `tab_list_clip`.
    let split_active = is_split_active(layout);
    let hover_a = state.motion.hover_alpha.clamp(0.0, 1.0);
    let label_a = state.motion.sidebar_label_alpha.clamp(0.0, 1.0);
    let gliding_indicator_y = state.motion.active_tab_indicator_pos;
    let clip = layout.tab_list_clip;
    if !clip.is_empty() {
        let icon_sz = scale_px(15, dpi).max(1) as u32;
        let close_icon_sz = scale_px(12, dpi).max(1) as u32;
        let bar_w = scale_px(3, dpi).max(2);
        let full_tab_h = scale_px(TAB_ROW_HEIGHT_LOGICAL, dpi).max(1);
        let full_new_tab_h = scale_px(NEW_TAB_HEIGHT_LOGICAL, dpi).max(1);
        let full_close_sz = scale_px(18, dpi).max(1);
        let mut has_primary_visible = false;

        for &(tab_id, raw_tab_rect, raw_close_rect) in &layout.tab_rects {
            let tab_rect = intersect_rect(raw_tab_rect, clip);
            if tab_rect.is_empty() {
                continue;
            }
            // Reconstruct full unclipped row geometry so partially scrolled rows slide smoothly
            // behind `tab_list_clip` without squishing pills, icons, or text.
            let unclipped_tab = unclipped_row_rect(tab_rect, clip, full_tab_h);
            let close_rect = intersect_rect(raw_close_rect, tab_rect);
            let tab = state.tabs.iter().find(|t| t.id == tab_id);
            let lifecycle = tab.map_or(TabLifecycleState::BackgroundLive, |t| t.lifecycle);
            let is_sleeping = lifecycle == TabLifecycleState::Sleeping;
            let is_primary_active = tab_id == state.active_tab_id;
            let is_visible_in_split = split_active && lifecycle == TabLifecycleState::Active;
            let is_active = is_primary_active || is_visible_in_split;
            let is_close_hovered = state.hovered_target == HitTarget::TabClose(tab_id);
            let is_hovered =
                state.hovered_target == HitTarget::Tab(tab_id) || is_close_hovered;

            if is_active {
                let border = if is_primary_active {
                    pal.accent_border_eff
                } else {
                    pal.border_eff
                };
                if pal.is_glass {
                    let (fill_top, fill_bot) = pill_sheen(pal.tab_active_eff, pal, 0.095);
                    draw_glass_pill_clipped(
                        pm,
                        unclipped_tab,
                        ctrl_r,
                        fill_top,
                        fill_bot,
                        pal.specular_top,
                        border,
                        1.0,
                        clip,
                    );
                } else {
                    draw_rounded_rect_clipped(
                        pm,
                        unclipped_tab,
                        ctrl_r,
                        Some(pal.tab_active_eff),
                        Some((border, 1.0)),
                        clip,
                    );
                }
                if is_primary_active && gliding_indicator_y.is_some() {
                    has_primary_visible = true;
                } else {
                    let bar_h = (unclipped_tab.h - scale_px(10, dpi))
                        .max(4)
                        .min(unclipped_tab.h);
                    let accent_bar = Rect::new(
                        unclipped_tab.x,
                        unclipped_tab.y + (unclipped_tab.h - bar_h) / 2,
                        bar_w.min(unclipped_tab.w),
                        bar_h,
                    );
                    if pal.is_glass && is_primary_active {
                        let glow_bar = Rect::new(
                            accent_bar.x,
                            accent_bar.y - 1,
                            accent_bar.w + scale_px(2, dpi).max(2),
                            accent_bar.h + 2,
                        );
                        draw_rounded_rect_clipped(
                            pm,
                            glow_bar,
                            glow_bar.w as f32 * 0.5,
                            Some(scale_alpha(pal.accent, 0.28)),
                            None,
                            clip,
                        );
                    }
                    draw_rounded_rect_clipped(
                        pm,
                        accent_bar,
                        bar_w as f32 * 0.5,
                        Some(theme.accent),
                        None,
                        clip,
                    );
                }
            } else if is_hovered {
                if pal.is_glass {
                    let (fill_top, fill_bot) = pill_sheen(pal.hover_eff, pal, 0.06);
                    draw_glass_pill_clipped(
                        pm,
                        unclipped_tab,
                        ctrl_r,
                        scale_alpha(fill_top, hover_a),
                        scale_alpha(fill_bot, hover_a),
                        scale_alpha(pal.specular_top, 0.72 * hover_a),
                        scale_alpha(pal.border_eff, hover_a),
                        1.0,
                        clip,
                    );
                } else {
                    draw_rounded_rect_clipped(
                        pm,
                        unclipped_tab,
                        ctrl_r,
                        Some(scale_alpha(pal.hover_eff, hover_a)),
                        None,
                        clip,
                    );
                }
            }

            let is_home_tab = tab.is_some_and(|t| t.url.eq_ignore_ascii_case(HOME_PAGE_URL));
            let favicon = if is_home_tab {
                None
            } else {
                state.tab_favicons.get(&tab_id)
            };
            let fallback_icon = if is_home_tab {
                IconId::Home
            } else if is_sleeping {
                IconId::Sleep
            } else {
                IconId::Globe
            };
            let icon_tint = if is_active {
                theme.fg
            } else {
                theme.muted_fg
            };
            let opacity = if is_sleeping { SLEEP_OPACITY } else { 1.0 };
            let (ix, iy) = if state.sidebar_expanded {
                let pad_x = scale_px(9, dpi);
                (
                    unclipped_tab.x + pad_x,
                    unclipped_tab.y + (unclipped_tab.h - icon_sz as i32) / 2,
                )
            } else {
                (
                    unclipped_tab.x + (unclipped_tab.w - icon_sz as i32) / 2,
                    unclipped_tab.y + (unclipped_tab.h - icon_sz as i32) / 2,
                )
            };
            if let Some(fav_pm) = favicon {
                blit_favicon_clipped(pm, fav_pm, ix, iy, icon_sz, clip, opacity);
            } else {
                draw_icon(pm, icons, fallback_icon, icon_sz, icon_tint, ix, iy, clip, opacity);
            }

            let show_audio = tab.is_some_and(|t| t.playing_audio);
            let show_pinned = tab.is_some_and(|t| t.pinned);
            if show_audio || show_pinned {
                let dot_sz = scale_px(if show_audio { 6 } else { 5 }, dpi).max(4);
                let ring_pad = scale_px(1, dpi).max(1);
                let outer_sz = dot_sz + ring_pad * 2;
                let dot_x = ix + icon_sz as i32 - dot_sz + scale_px(2, dpi);
                let dot_y = iy + icon_sz as i32 - dot_sz + scale_px(2, dpi);
                let row_bg = if is_active {
                    pal.tab_active_eff
                } else if is_hovered {
                    pal.hover_eff
                } else {
                    pal.surface_eff
                };
                let ring_rect =
                    Rect::new(dot_x - ring_pad, dot_y - ring_pad, outer_sz, outer_sz);
                draw_rounded_rect_clipped(
                    pm,
                    ring_rect,
                    outer_sz as f32 * 0.5,
                    Some(row_bg),
                    None,
                    clip,
                );
                let dot_rect = Rect::new(dot_x, dot_y, dot_sz, dot_sz);
                draw_rounded_rect_clipped(
                    pm,
                    dot_rect,
                    dot_sz as f32 * 0.5,
                    Some(theme.accent),
                    None,
                    clip,
                );
            }

            if state.sidebar_expanded {
                let show_close =
                    !close_rect.is_empty() && (is_primary_active || is_hovered || is_close_hovered);
                let title_right = if show_close {
                    close_rect.x - scale_px(4, dpi)
                } else {
                    unclipped_tab.right() - scale_px(8, dpi)
                };
                let title_x = ix + icon_sz as i32 + scale_px(7, dpi);
                let title_w = (title_right - title_x).max(0);
                if title_w > 0 && label_a > 0.01 {
                    let title = tab.map_or("", |t| t.title.as_str());
                    let base_fg = if is_active { theme.fg } else { theme.muted_fg };
                    let text_color = if is_sleeping {
                        Color::rgba(base_fg.r, base_fg.g, base_fg.b, 0x80)
                            .opaque_over(pal.surface_eff)
                    } else {
                        base_fg
                    };
                    let title_rect = Rect::new(title_x, unclipped_tab.y, title_w, unclipped_tab.h);
                    text.draw_line(
                        pm,
                        title,
                        title_rect,
                        11.5 * dpi,
                        scale_alpha(text_color, label_a),
                        false,
                        is_primary_active,
                        TextAlign::Left,
                        clip,
                    );
                }

                if show_close {
                    let unclipped_close = Rect::new(
                        close_rect.x,
                        unclipped_tab.y + (unclipped_tab.h - full_close_sz) / 2,
                        close_rect.w,
                        full_close_sz,
                    );
                    if is_close_hovered {
                        draw_rounded_rect_clipped(
                            pm,
                            unclipped_close,
                            4.0 * dpi,
                            Some(scale_alpha(pal.hover_eff, hover_a)),
                            None,
                            clip,
                        );
                    }
                    let cx = unclipped_close.x + (unclipped_close.w - close_icon_sz as i32) / 2;
                    let cy = unclipped_close.y + (unclipped_close.h - close_icon_sz as i32) / 2;
                    let close_tint = if is_close_hovered {
                        mix_color(theme.muted_fg, theme.fg, hover_a)
                    } else {
                        theme.muted_fg
                    };
                    draw_icon(
                        pm,
                        icons,
                        IconId::Close,
                        close_icon_sz,
                        close_tint,
                        cx,
                        cy,
                        clip,
                        1.0,
                    );
                }
            }
        }

        if let Some(ind_cy) = gliding_indicator_y {
            if has_primary_visible {
                let glide_h = scale_px(18, dpi).max(6).min(clip.h);
                let min_y = clip.y;
                let max_y = (clip.bottom() - glide_h).max(min_y);
                let bar_y = (ind_cy.round() as i32 - glide_h / 2).clamp(min_y, max_y);
                let accent_bar = Rect::new(clip.x, bar_y, bar_w.min(clip.w), glide_h);
                if pal.is_glass {
                    let glow_bar = Rect::new(
                        accent_bar.x,
                        accent_bar.y - 1,
                        accent_bar.w + scale_px(2, dpi).max(2),
                        accent_bar.h + 2,
                    );
                    draw_rounded_rect_clipped(
                        pm,
                        glow_bar,
                        glow_bar.w as f32 * 0.5,
                        Some(scale_alpha(pal.accent, 0.28)),
                        None,
                        clip,
                    );
                }
                draw_rounded_rect_clipped(
                    pm,
                    accent_bar,
                    bar_w as f32 * 0.5,
                    Some(theme.accent),
                    None,
                    clip,
                );
            }
        }

        // NewTab button clipped strictly inside `tab_list_clip`.
        let new_tab_rect = intersect_rect(layout.new_tab_btn, clip);
        if !new_tab_rect.is_empty() {
            let unclipped_new_tab = unclipped_row_rect(new_tab_rect, clip, full_new_tab_h);
            let hovered = state.hovered_target == HitTarget::NewTab;
            if hovered {
                draw_rounded_rect_clipped(
                    pm,
                    unclipped_new_tab,
                    ctrl_r,
                    Some(scale_alpha(pal.hover_eff, hover_a)),
                    Some((scale_alpha(pal.border_eff, hover_a), 1.0)),
                    clip,
                );
            }
            let plus_tint = if hovered {
                mix_color(theme.muted_fg, theme.fg, hover_a)
            } else {
                theme.muted_fg
            };
            if state.sidebar_expanded && unclipped_new_tab.w >= scale_px(90, dpi) {
                let ix = unclipped_new_tab.x + scale_px(9, dpi);
                let iy = unclipped_new_tab.y + (unclipped_new_tab.h - icon_sz as i32) / 2;
                draw_icon(pm, icons, IconId::Plus, icon_sz, plus_tint, ix, iy, clip, 1.0);
                let lx = ix + icon_sz as i32 + scale_px(7, dpi);
                let lw = (unclipped_new_tab.right() - scale_px(8, dpi) - lx).max(0);
                if lw > 0 && label_a > 0.01 {
                    let label_rect =
                        Rect::new(lx, unclipped_new_tab.y, lw, unclipped_new_tab.h);
                    text.draw_line(
                        pm,
                        "Yeni Sekme",
                        label_rect,
                        11.5 * dpi,
                        scale_alpha(plus_tint, label_a),
                        false,
                        false,
                        TextAlign::Left,
                        clip,
                    );
                }
            } else {
                let ix = unclipped_new_tab.x + (unclipped_new_tab.w - icon_sz as i32) / 2;
                let iy = unclipped_new_tab.y + (unclipped_new_tab.h - icon_sz as i32) / 2;
                draw_icon(pm, icons, IconId::Plus, icon_sz, plus_tint, ix, iy, clip, 1.0);
            }
        }
    }

    // Bottom workspace vector icons (+ short label when sidebar expanded and wide enough).
    for &(ws_id, ws_rect) in &layout.workspace_rects {
        if ws_rect.is_empty() {
            continue;
        }
        let is_active = ws_id == state.active_workspace_id;
        let is_hovered = state.hovered_target == HitTarget::Workspace(ws_id);
        let (fill, border, icon_tint, fg) = if is_active {
            (
                pal.accent_soft_eff,
                pal.accent_border_eff,
                theme.accent,
                theme.fg,
            )
        } else if is_hovered {
            (
                mix_color(pal.input_bg_eff, pal.hover_eff, hover_a),
                pal.border_eff,
                mix_color(theme.muted_fg, theme.fg, hover_a),
                mix_color(theme.muted_fg, theme.fg, hover_a),
            )
        } else {
            (
                pal.input_bg_eff,
                pal.border_eff,
                theme.muted_fg,
                theme.muted_fg,
            )
        };
        let (fill_top, fill_bot) = pill_sheen(
            fill,
            pal,
            if is_active {
                0.095
            } else if is_hovered {
                0.04 + 0.02 * hover_a
            } else {
                0.04
            },
        );
        let spec = scale_alpha(
            pal.specular_top,
            if is_active {
                1.0
            } else if is_hovered {
                0.45 + (0.78 - 0.45) * hover_a
            } else {
                0.45
            },
        );
        draw_glass_pill(pm, ws_rect, ctrl_r, fill_top, fill_bot, spec, border, 1.0);

        let ws_name = state
            .workspaces
            .iter()
            .find(|w| w.id == ws_id)
            .map_or("", |w| w.name.as_str());
        let ws_icon = workspace_icon(ws_name);
        let ws_icon_sz = scale_px(if state.sidebar_expanded { 12 } else { 15 }, dpi).max(1) as u32;
        let label = short_workspace_label(ws_name);
        let show_label = state.sidebar_expanded
            && !label.is_empty()
            && ws_rect.w >= scale_px(46, dpi);
        if show_label {
            let pad_x = scale_px(4, dpi);
            let gap = scale_px(3, dpi);
            let ix = ws_rect.x + pad_x;
            let iy = ws_rect.y + (ws_rect.h - ws_icon_sz as i32) / 2;
            draw_icon(pm, icons, ws_icon, ws_icon_sz, icon_tint, ix, iy, ws_rect, 1.0);
            let tx = ix + ws_icon_sz as i32 + gap;
            let tw = (ws_rect.right() - pad_x - tx).max(0);
            if tw > 0 && label_a > 0.01 {
                let text_rect = Rect::new(tx, ws_rect.y, tw, ws_rect.h);
                text.draw_line(
                    pm,
                    label,
                    text_rect,
                    9.5 * dpi,
                    scale_alpha(fg, label_a),
                    false,
                    is_active,
                    TextAlign::Left,
                    ws_rect,
                );
            }
        } else {
            let ix = ws_rect.x + (ws_rect.w - ws_icon_sz as i32) / 2;
            let iy = ws_rect.y + (ws_rect.h - ws_icon_sz as i32) / 2;
            draw_icon(pm, icons, ws_icon, ws_icon_sz, icon_tint, ix, iy, ws_rect, 1.0);
        }
    }

    // Bottom Settings button.
    if !layout.settings_btn.is_empty() {
        let srect = layout.settings_btn;
        let hovered = state.hovered_target == HitTarget::Settings;
        if hovered {
            if pal.is_glass {
                let (ft, fb) = pill_sheen(pal.hover_eff, pal, 0.065);
                draw_glass_pill_clipped(
                    pm,
                    srect,
                    ctrl_r,
                    scale_alpha(ft, hover_a),
                    scale_alpha(fb, hover_a),
                    scale_alpha(pal.specular_top, 0.72 * hover_a),
                    scale_alpha(pal.border_eff, hover_a),
                    1.0,
                    rail,
                );
            } else {
                draw_rounded_rect(pm, srect, ctrl_r, Some(scale_alpha(pal.hover_eff, hover_a)), None);
            }
        }
        let tint = if hovered {
            mix_color(theme.muted_fg, theme.fg, hover_a)
        } else {
            theme.muted_fg
        };
        let icon_sz = scale_px(15, dpi).max(1) as u32;
        if state.sidebar_expanded && srect.w >= scale_px(90, dpi) {
            let ix = srect.x + scale_px(9, dpi);
            let iy = srect.y + (srect.h - icon_sz as i32) / 2;
            draw_icon(pm, icons, IconId::Settings, icon_sz, tint, ix, iy, rail, 1.0);
            let lx = ix + icon_sz as i32 + scale_px(7, dpi);
            let lw = (srect.right() - scale_px(8, dpi) - lx).max(0);
            if lw > 0 && label_a > 0.01 {
                let label_rect = Rect::new(lx, srect.y, lw, srect.h);
                text.draw_line(
                    pm,
                    "Ayarlar",
                    label_rect,
                    11.5 * dpi,
                    scale_alpha(tint, label_a),
                    false,
                    false,
                    TextAlign::Left,
                    srect,
                );
            }
        } else {
            let ix = srect.x + (srect.w - icon_sz as i32) / 2;
            let iy = srect.y + (srect.h - icon_sz as i32) / 2;
            draw_icon(pm, icons, IconId::Settings, icon_sz, tint, ix, iy, rail, 1.0);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_icon_button(
    pm: &mut tiny_skia::PixmapMut<'_>,
    rect: Rect,
    icon_id: IconId,
    icon_sz: u32,
    hovered: bool,
    active: bool,
    hover_alpha: f32,
    theme: &ThemeTokens,
    pal: &ChromePalette,
    radius: f32,
    clip: Rect,
    icons: &mut IconCache,
) {
    if rect.is_empty() {
        return;
    }
    let ha = hover_alpha.clamp(0.0, 1.0);
    if active {
        let (fill_top, fill_bot) = pill_sheen(pal.accent_soft_eff, pal, 0.09);
        draw_glass_pill(
            pm,
            rect,
            radius,
            fill_top,
            fill_bot,
            pal.specular_top,
            pal.accent_border_eff,
            1.0,
        );
    } else if hovered {
        if pal.is_glass {
            let (fill_top, fill_bot) = pill_sheen(pal.hover_eff, pal, 0.065);
            draw_glass_pill(
                pm,
                rect,
                radius,
                scale_alpha(fill_top, ha),
                scale_alpha(fill_bot, ha),
                scale_alpha(pal.specular_top, 0.78 * ha),
                scale_alpha(pal.border_eff, ha),
                1.0,
            );
        } else {
            draw_rounded_rect(pm, rect, radius, Some(scale_alpha(pal.hover_eff, ha)), None);
        }
    }
    let tint = if active {
        theme.accent
    } else if hovered {
        mix_color(theme.muted_fg, theme.fg, ha)
    } else {
        theme.muted_fg
    };
    let ix = rect.x + (rect.w - icon_sz as i32) / 2;
    let iy = rect.y + (rect.h - icon_sz as i32) / 2;
    draw_icon(pm, icons, icon_id, icon_sz, tint, ix, iy, clip, 1.0);
}

#[allow(clippy::too_many_arguments)]
fn draw_window_button(
    pm: &mut tiny_skia::PixmapMut<'_>,
    rect: Rect,
    icon_id: IconId,
    icon_sz: u32,
    hovered: bool,
    is_close: bool,
    hover_alpha: f32,
    theme: &ThemeTokens,
    pal: &ChromePalette,
    clip: Rect,
    icons: &mut IconCache,
) {
    if rect.is_empty() {
        return;
    }
    let ha = hover_alpha.clamp(0.0, 1.0);
    if hovered {
        let bg = if is_close {
            WIN_CLOSE_HOVER_RED
        } else {
            pal.hover_eff
        };
        fill_rect(pm, rect, scale_alpha(bg, ha));
    }
    let tint = if hovered && is_close {
        mix_color(theme.muted_fg, WIN_CLOSE_HOVER_FG, ha)
    } else if hovered {
        mix_color(theme.muted_fg, theme.fg, ha)
    } else {
        theme.muted_fg
    };
    let ix = rect.x + (rect.w - icon_sz as i32) / 2;
    let iy = rect.y + (rect.h - icon_sz as i32) / 2;
    draw_icon(pm, icons, icon_id, icon_sz, tint, ix, iy, clip, 1.0);
}

#[allow(clippy::too_many_arguments)]
fn draw_icon(
    pm: &mut tiny_skia::PixmapMut<'_>,
    icons: &mut IconCache,
    id: IconId,
    size_px: u32,
    tint: Color,
    dst_x: i32,
    dst_y: i32,
    clip: Rect,
    opacity: f32,
) {
    if let Some(icon_pm) = icons.get_pixmap(id, size_px, tint) {
        blit_pixmap_clipped(pm, icon_pm, dst_x, dst_y, clip, opacity);
    }
}

fn workspace_icon(name: &str) -> IconId {
    let lower = name.to_lowercase();
    if lower.contains("video") || lower.contains("flow") || lower.contains("medya") {
        IconId::WsVideo
    } else if lower.contains("oyun") || lower.contains("game") {
        IconId::WsGame
    } else {
        IconId::WsGeneral
    }
}

fn short_workspace_label(name: &str) -> &str {
    let trimmed = name.trim();
    let head = trimmed.split('/').next().unwrap_or(trimmed).trim();
    if head.is_empty() {
        trimmed
    } else {
        head
    }
}

fn blit_favicon_clipped(
    pm: &mut tiny_skia::PixmapMut<'_>,
    fav_pm: &tiny_skia::Pixmap,
    slot_x: i32,
    slot_y: i32,
    slot_sz: u32,
    clip: Rect,
    opacity: f32,
) {
    let fw = fav_pm.width();
    let fh = fav_pm.height();
    if fw == 0 || fh == 0 || slot_sz == 0 {
        return;
    }
    if fw == slot_sz && fh == slot_sz {
        blit_pixmap_clipped(pm, fav_pm, slot_x, slot_y, clip, opacity);
        return;
    }
    let scale = (slot_sz as f32 / fw as f32).min(slot_sz as f32 / fh as f32);
    let draw_w = fw as f32 * scale;
    let draw_h = fh as f32 * scale;
    let tx = (slot_sz as f32 - draw_w) * 0.5;
    let ty = (slot_sz as f32 - draw_h) * 0.5;
    let Some(mut scaled) = tiny_skia::Pixmap::new(slot_sz, slot_sz) else {
        return;
    };
    let paint = tiny_skia::PixmapPaint {
        quality: tiny_skia::FilterQuality::Bilinear,
        ..tiny_skia::PixmapPaint::default()
    };
    scaled.draw_pixmap(
        0,
        0,
        fav_pm.as_ref(),
        &paint,
        tiny_skia::Transform::from_scale(scale, scale).post_translate(tx, ty),
        None,
    );
    blit_pixmap_clipped(pm, &scaled, slot_x, slot_y, clip, opacity);
}

fn unclipped_row_rect(clipped: Rect, clip: Rect, full_h: i32) -> Rect {
    if clipped.h >= full_h {
        return clipped;
    }
    let y = if clipped.y == clip.y && clipped.bottom() < clip.bottom() {
        clipped.bottom() - full_h
    } else {
        clipped.y
    };
    Rect::new(clipped.x, y, clipped.w, full_h)
}

fn unclipped_col_rect(clipped: Rect, clip: Rect, full_w: i32, full_h: i32) -> Rect {
    if clipped.w >= full_w {
        return Rect::new(clipped.x, clipped.y, clipped.w, full_h);
    }
    let x = if clipped.x == clip.x && clipped.right() < clip.right() {
        clipped.right() - full_w
    } else {
        clipped.x
    };
    Rect::new(x, clipped.y, full_w, full_h)
}

#[allow(clippy::too_many_arguments)]
fn draw_glass_pill(
    pixmap: &mut tiny_skia::PixmapMut<'_>,
    rect: Rect,
    radius: f32,
    fill_top: Color,
    fill_bot: Color,
    specular_top: Color,
    border: Color,
    stroke_w: f32,
) {
    if rect.is_empty() {
        return;
    }
    let pm_rect = Rect::new(0, 0, pixmap.width() as i32, pixmap.height() as i32);
    let clip = intersect_rect(rect, pm_rect);
    if clip.is_empty() {
        return;
    }
    fill_rounded_rect_linear_v(pixmap, rect, radius, fill_top, fill_bot);
    draw_specular_top_edge(pixmap, rect, radius, specular_top, clip);
    if border.a > 0 {
        draw_rounded_rect(pixmap, rect, radius, None, Some((border, stroke_w)));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_glass_pill_clipped(
    pixmap: &mut tiny_skia::PixmapMut<'_>,
    rect: Rect,
    radius: f32,
    fill_top: Color,
    fill_bot: Color,
    specular_top: Color,
    border: Color,
    stroke_w: f32,
    clip: Rect,
) {
    if rect.is_empty() || clip.is_empty() {
        return;
    }
    if rect.x >= clip.x
        && rect.y >= clip.y
        && rect.right() <= clip.right()
        && rect.bottom() <= clip.bottom()
    {
        draw_glass_pill(pixmap, rect, radius, fill_top, fill_bot, specular_top, border, stroke_w);
        return;
    }
    let pm_rect = Rect::new(0, 0, pixmap.width() as i32, pixmap.height() as i32);
    let visible = intersect_rect(intersect_rect(rect, clip), pm_rect);
    if visible.is_empty() {
        return;
    }
    let Some(mut tmp) = tiny_skia::Pixmap::new(rect.w as u32, rect.h as u32) else {
        return;
    };
    let pm_w = pixmap.width() as usize;
    let tmp_w = rect.w as usize;
    let row_bytes = visible.w as usize * 4;
    let tx = (visible.x - rect.x) as usize;
    {
        let src_pm = pixmap.data_mut();
        let dst_tmp = tmp.data_mut();
        for y in visible.y..visible.bottom() {
            let ty = (y - rect.y) as usize;
            let src_off = (y as usize * pm_w + visible.x as usize) * 4;
            let dst_off = (ty * tmp_w + tx) * 4;
            dst_tmp[dst_off..dst_off + row_bytes]
                .copy_from_slice(&src_pm[src_off..src_off + row_bytes]);
        }
    }
    draw_glass_pill(
        &mut tmp.as_mut(),
        Rect::new(0, 0, rect.w, rect.h),
        radius,
        fill_top,
        fill_bot,
        specular_top,
        border,
        stroke_w,
    );
    let src_tmp = tmp.data();
    let dst_pm = pixmap.data_mut();
    for y in visible.y..visible.bottom() {
        let ty = (y - rect.y) as usize;
        let src_off = (ty * tmp_w + tx) * 4;
        let dst_off = (y as usize * pm_w + visible.x as usize) * 4;
        dst_pm[dst_off..dst_off + row_bytes]
            .copy_from_slice(&src_tmp[src_off..src_off + row_bytes]);
    }
}

fn fill_rounded_rect_linear_v(
    pixmap: &mut tiny_skia::PixmapMut<'_>,
    rect: Rect,
    radius: f32,
    top_color: Color,
    bot_color: Color,
) {
    if rect.is_empty() || (top_color.a == 0 && bot_color.a == 0) {
        return;
    }
    if top_color == bot_color {
        draw_rounded_rect(pixmap, rect, radius, Some(top_color), None);
        return;
    }
    let Some(path) =
        build_rounded_rect_path(rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32, radius)
    else {
        return;
    };
    let Some(shader) = tiny_skia::LinearGradient::new(
        tiny_skia::Point::from_xy(rect.x as f32, rect.y as f32),
        tiny_skia::Point::from_xy(rect.x as f32, rect.bottom() as f32),
        vec![
            tiny_skia::GradientStop::new(0.0, to_skia_color(top_color)),
            tiny_skia::GradientStop::new(1.0, to_skia_color(bot_color)),
        ],
        tiny_skia::SpreadMode::Pad,
        tiny_skia::Transform::identity(),
    ) else {
        draw_rounded_rect(pixmap, rect, radius, Some(top_color), None);
        return;
    };
    let paint = tiny_skia::Paint {
        shader,
        anti_alias: true,
        ..tiny_skia::Paint::default()
    };
    pixmap.fill_path(
        &path,
        &paint,
        tiny_skia::FillRule::Winding,
        tiny_skia::Transform::identity(),
        None,
    );
}

fn fill_rect_linear_v(
    pm: &mut tiny_skia::PixmapMut<'_>,
    rect: Rect,
    top_color: Color,
    bot_color: Color,
) {
    if rect.is_empty() || (top_color.a == 0 && bot_color.a == 0) {
        return;
    }
    if top_color == bot_color {
        fill_rect(pm, rect, top_color);
        return;
    }
    let Some(skia_rect) =
        tiny_skia::Rect::from_xywh(rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32)
    else {
        return;
    };
    let Some(shader) = tiny_skia::LinearGradient::new(
        tiny_skia::Point::from_xy(rect.x as f32, rect.y as f32),
        tiny_skia::Point::from_xy(rect.x as f32, rect.bottom() as f32),
        vec![
            tiny_skia::GradientStop::new(0.0, to_skia_color(top_color)),
            tiny_skia::GradientStop::new(1.0, to_skia_color(bot_color)),
        ],
        tiny_skia::SpreadMode::Pad,
        tiny_skia::Transform::identity(),
    ) else {
        fill_rect(pm, rect, top_color);
        return;
    };
    let paint = tiny_skia::Paint {
        shader,
        anti_alias: false,
        ..tiny_skia::Paint::default()
    };
    pm.fill_rect(skia_rect, &paint, tiny_skia::Transform::identity(), None);
}

fn fill_radial_glow(
    pm: &mut tiny_skia::PixmapMut<'_>,
    clip_rect: Rect,
    cx: f32,
    cy: f32,
    radius: f32,
    inner_color: Color,
) {
    if clip_rect.is_empty() || inner_color.a == 0 || !radius.is_finite() || radius <= 1.0 {
        return;
    }
    let Some(skia_rect) = tiny_skia::Rect::from_xywh(
        clip_rect.x as f32,
        clip_rect.y as f32,
        clip_rect.w as f32,
        clip_rect.h as f32,
    ) else {
        return;
    };
    let transparent = Color::rgba(inner_color.r, inner_color.g, inner_color.b, 0);
    let Some(shader) = tiny_skia::RadialGradient::new(
        tiny_skia::Point::from_xy(cx, cy),
        0.0,
        tiny_skia::Point::from_xy(cx, cy),
        radius,
        vec![
            tiny_skia::GradientStop::new(0.0, to_skia_color(inner_color)),
            tiny_skia::GradientStop::new(1.0, to_skia_color(transparent)),
        ],
        tiny_skia::SpreadMode::Pad,
        tiny_skia::Transform::identity(),
    ) else {
        return;
    };
    let paint = tiny_skia::Paint {
        shader,
        anti_alias: false,
        ..tiny_skia::Paint::default()
    };
    pm.fill_rect(skia_rect, &paint, tiny_skia::Transform::identity(), None);
}

fn draw_specular_top_edge(
    pm: &mut tiny_skia::PixmapMut<'_>,
    rect: Rect,
    radius: f32,
    color: Color,
    clip: Rect,
) {
    if rect.w < 4 || rect.h < 3 || color.a == 0 {
        return;
    }
    let r_clamped = if radius.is_finite() {
        radius.clamp(0.0, rect.w.min(rect.h) as f32 * 0.5)
    } else {
        0.0
    };
    let inset = (r_clamped * 0.65).ceil() as i32;
    let x1 = rect.x + inset.max(1);
    let x2 = rect.right() - inset.max(1);
    let y = rect.y + 1;
    draw_hline_clipped(pm, x1, x2, y, color, clip);
}

fn draw_hline_clipped(
    pm: &mut tiny_skia::PixmapMut<'_>,
    x1: i32,
    x2: i32,
    y: i32,
    color: Color,
    clip: Rect,
) {
    if x2 <= x1 || color.a == 0 {
        return;
    }
    let line = intersect_rect(Rect::new(x1, y, x2 - x1, 1), clip);
    if line.is_empty() {
        return;
    }
    fill_rect(pm, line, color);
}

fn draw_rounded_rect_clipped(
    pixmap: &mut tiny_skia::PixmapMut<'_>,
    rect: Rect,
    radius: f32,
    fill: Option<Color>,
    stroke: Option<(Color, f32)>,
    clip: Rect,
) {
    if rect.is_empty() || clip.is_empty() {
        return;
    }
    if rect.x >= clip.x
        && rect.y >= clip.y
        && rect.right() <= clip.right()
        && rect.bottom() <= clip.bottom()
    {
        draw_rounded_rect(pixmap, rect, radius, fill, stroke);
        return;
    }
    let pm_rect = Rect::new(0, 0, pixmap.width() as i32, pixmap.height() as i32);
    let visible = intersect_rect(intersect_rect(rect, clip), pm_rect);
    if visible.is_empty() {
        return;
    }
    let Some(mut tmp) = tiny_skia::Pixmap::new(rect.w as u32, rect.h as u32) else {
        return;
    };
    // Seed `tmp` with visible destination pixels so tiny-skia blends identically
    // to an unclipped draw (zero edge fringe, zero LSB drift), then copy back only `visible`.
    let pm_w = pixmap.width() as usize;
    let tmp_w = rect.w as usize;
    let row_bytes = visible.w as usize * 4;
    let tx = (visible.x - rect.x) as usize;
    {
        let src_pm = pixmap.data_mut();
        let dst_tmp = tmp.data_mut();
        for y in visible.y..visible.bottom() {
            let ty = (y - rect.y) as usize;
            let src_off = (y as usize * pm_w + visible.x as usize) * 4;
            let dst_off = (ty * tmp_w + tx) * 4;
            dst_tmp[dst_off..dst_off + row_bytes]
                .copy_from_slice(&src_pm[src_off..src_off + row_bytes]);
        }
    }
    draw_rounded_rect(
        &mut tmp.as_mut(),
        Rect::new(0, 0, rect.w, rect.h),
        radius,
        fill,
        stroke,
    );
    let src_tmp = tmp.data();
    let dst_pm = pixmap.data_mut();
    for y in visible.y..visible.bottom() {
        let ty = (y - rect.y) as usize;
        let src_off = (ty * tmp_w + tx) * 4;
        let dst_off = (y as usize * pm_w + visible.x as usize) * 4;
        dst_pm[dst_off..dst_off + row_bytes]
            .copy_from_slice(&src_tmp[src_off..src_off + row_bytes]);
    }
}

pub(crate) fn draw_rounded_rect(
    pixmap: &mut tiny_skia::PixmapMut<'_>,
    rect: Rect,
    radius: f32,
    fill: Option<Color>,
    stroke: Option<(Color, f32)>,
) {
    if rect.is_empty() {
        return;
    }
    let x = rect.x as f32;
    let y = rect.y as f32;
    let w = rect.w as f32;
    let h = rect.h as f32;

    if let Some(fill_color) = fill {
        if fill_color.a > 0 {
            if let Some(path) = build_rounded_rect_path(x, y, w, h, radius) {
                let mut paint = tiny_skia::Paint::default();
                paint.set_color(to_skia_color(fill_color));
                paint.anti_alias = true;
                pixmap.fill_path(
                    &path,
                    &paint,
                    tiny_skia::FillRule::Winding,
                    tiny_skia::Transform::identity(),
                    None,
                );
            }
        }
    }

    if let Some((stroke_color, stroke_w)) = stroke {
        let sw = if stroke_w.is_finite() {
            stroke_w.max(0.5)
        } else {
            1.0
        };
        if stroke_color.a > 0 && w > sw && h > sw {
            let inset = sw * 0.5;
            if let Some(path) = build_rounded_rect_path(
                x + inset,
                y + inset,
                w - sw,
                h - sw,
                (radius - inset).max(0.0),
            ) {
                let mut paint = tiny_skia::Paint::default();
                paint.set_color(to_skia_color(stroke_color));
                paint.anti_alias = true;
                let skia_stroke = tiny_skia::Stroke {
                    width: sw,
                    ..tiny_skia::Stroke::default()
                };
                pixmap.stroke_path(
                    &path,
                    &paint,
                    &skia_stroke,
                    tiny_skia::Transform::identity(),
                    None,
                );
            }
        }
    }
}

fn build_rounded_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<tiny_skia::Path> {
    if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0
    {
        return None;
    }
    let r = if radius.is_finite() {
        radius.clamp(0.0, w.min(h) * 0.5)
    } else {
        0.0
    };
    if r <= 0.01 {
        let skia_rect = tiny_skia::Rect::from_xywh(x, y, w, h)?;
        return Some(tiny_skia::PathBuilder::from_rect(skia_rect));
    }

    let c = r * ROUNDED_CORNER_KAPPA;
    let right = x + w;
    let bottom = y + h;
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(right - r, y);
    pb.cubic_to(right - r + c, y, right, y + r - c, right, y + r);
    pb.line_to(right, bottom - r);
    pb.cubic_to(right, bottom - r + c, right - r + c, bottom, right - r, bottom);
    pb.line_to(x + r, bottom);
    pb.cubic_to(x + r - c, bottom, x, bottom - r + c, x, bottom - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - c, x + r - c, y, x + r, y);
    pb.close();
    pb.finish()
}

pub(crate) fn fill_rect(pm: &mut tiny_skia::PixmapMut<'_>, rect: Rect, color: Color) {
    if rect.is_empty() || color.a == 0 {
        return;
    }
    let pm_rect = Rect::new(0, 0, pm.width() as i32, pm.height() as i32);
    let clipped = intersect_rect(rect, pm_rect);
    if clipped.is_empty() {
        return;
    }
    let pm_w = pm.width() as usize;
    let data = pm.data_mut();
    let src_premul = to_premul_rgba(color);

    if color.a == 0xFF {
        for y in clipped.y..clipped.bottom() {
            let row_start = (y as usize * pm_w + clipped.x as usize) * 4;
            let row_end = row_start + clipped.w as usize * 4;
            for dst in data[row_start..row_end].as_chunks_mut::<4>().0 {
                *dst = src_premul;
            }
        }
    } else {
        for y in clipped.y..clipped.bottom() {
            let row_start = (y as usize * pm_w + clipped.x as usize) * 4;
            let row_end = row_start + clipped.w as usize * 4;
            for dst in data[row_start..row_end].as_chunks_mut::<4>().0 {
                blend_premul_over(dst, src_premul);
            }
        }
    }
}

fn blit_pixmap_clipped(
    dst_pm: &mut tiny_skia::PixmapMut<'_>,
    src_pm: &tiny_skia::Pixmap,
    dst_x: i32,
    dst_y: i32,
    clip: Rect,
    opacity: f32,
) {
    let op_u8 = if opacity.is_finite() {
        (opacity.clamp(0.0, 1.0) * 255.0).round() as u32
    } else {
        255
    };
    if op_u8 == 0 {
        return;
    }
    let dst_bounds = Rect::new(0, 0, dst_pm.width() as i32, dst_pm.height() as i32);
    let src_dest_rect = Rect::new(dst_x, dst_y, src_pm.width() as i32, src_pm.height() as i32);
    let target = intersect_rect(intersect_rect(src_dest_rect, clip), dst_bounds);
    if target.is_empty() {
        return;
    }

    let dst_w = dst_pm.width() as usize;
    let src_w = src_pm.width() as usize;
    let dst_data = dst_pm.data_mut();
    let src_data = src_pm.data();

    for y in target.y..target.bottom() {
        let sy = (y as i64 - dst_y as i64) as usize;
        let sx_start = (target.x as i64 - dst_x as i64) as usize;
        let row_pixels = target.w as usize;
        let src_off = (sy * src_w + sx_start) * 4;
        let dst_off = (y as usize * dst_w + target.x as usize) * 4;
        let src_slice = &src_data[src_off..src_off + row_pixels * 4];
        let dst_slice = &mut dst_data[dst_off..dst_off + row_pixels * 4];

        for (src, dst) in src_slice
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst_slice.as_chunks_mut::<4>().0.iter_mut())
        {
            if src[3] == 0 {
                continue;
            }
            let premul = if op_u8 == 255 {
                [src[0], src[1], src[2], src[3]]
            } else {
                [
                    ((src[0] as u32 * op_u8 + 127) / 255) as u8,
                    ((src[1] as u32 * op_u8 + 127) / 255) as u8,
                    ((src[2] as u32 * op_u8 + 127) / 255) as u8,
                    ((src[3] as u32 * op_u8 + 127) / 255) as u8,
                ]
            };
            blend_premul_over(dst, premul);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn blend_mask_glyph(
    dst_data: &mut [u8],
    dst_w: i32,
    gx: i32,
    gy: i32,
    gw: i32,
    gh: i32,
    mask: &[u8],
    color: Color,
    clip: Rect,
) {
    let glyph_rect = Rect::new(gx, gy, gw, gh);
    let target = intersect_rect(glyph_rect, clip);
    if target.is_empty() || dst_w <= 0 {
        return;
    }
    let stride = dst_w as usize;
    let g_stride = gw as usize;
    let base_alpha = color.a as u32;

    for y in target.y..target.bottom() {
        let sy = (y - gy) as usize;
        for x in target.x..target.right() {
            let sx = (x - gx) as usize;
            let Some(&cov) = mask.get(sy * g_stride + sx) else {
                continue;
            };
            if cov == 0 {
                continue;
            }
            let sa = (cov as u32 * base_alpha + 127) / 255;
            if sa == 0 {
                continue;
            }
            let sr = ((color.r as u32 * sa + 127) / 255) as u8;
            let sg = ((color.g as u32 * sa + 127) / 255) as u8;
            let sb = ((color.b as u32 * sa + 127) / 255) as u8;
            let off = (y as usize * stride + x as usize) * 4;
            if let Some(dst) = dst_data.get_mut(off..off + 4) {
                blend_premul_over(dst, [sr, sg, sb, sa as u8]);
            }
        }
    }
}

fn is_color_outline_source(source: &impl std::fmt::Debug) -> bool {
    use std::fmt::Write;
    struct PrefixMatch<'a> {
        target: &'a [u8],
        pos: usize,
        matched: bool,
    }
    impl Write for PrefixMatch<'_> {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            for b in s.bytes() {
                if self.pos < self.target.len() {
                    if b != self.target[self.pos] {
                        self.matched = false;
                    }
                    self.pos += 1;
                }
            }
            Ok(())
        }
    }
    let mut matcher = PrefixMatch {
        target: b"ColorOutline(",
        pos: 0,
        matched: true,
    };
    let _ = write!(&mut matcher, "{source:?}");
    matcher.matched && matcher.pos >= matcher.target.len()
}

#[allow(clippy::too_many_arguments)]
fn blend_color_glyph(
    dst_data: &mut [u8],
    dst_w: i32,
    gx: i32,
    gy: i32,
    gw: i32,
    gh: i32,
    rgba: &[u8],
    tint_alpha: u8,
    premultiplied: bool,
    clip: Rect,
) {
    let glyph_rect = Rect::new(gx, gy, gw, gh);
    let target = intersect_rect(glyph_rect, clip);
    if target.is_empty() || dst_w <= 0 {
        return;
    }
    let stride = dst_w as usize;
    let g_stride = gw as usize * 4;
    let base_a = tint_alpha as u32;

    for y in target.y..target.bottom() {
        let sy = (y - gy) as usize;
        for x in target.x..target.right() {
            let sx = (x - gx) as usize * 4;
            let Some(src) = rgba.get(sy * g_stride + sx..sy * g_stride + sx + 4) else {
                continue;
            };
            let sa = (src[3] as u32 * base_a + 127) / 255;
            if sa == 0 {
                continue;
            }
            // swash ColorOutline layers are already premultiplied RGBA; only scale by tint_alpha.
            // Straight-RGBA bitmap sources must be premultiplied by `sa`.
            let (sr, sg, sb) = if premultiplied {
                (
                    (((src[0] as u32 * base_a + 127) / 255).min(sa)) as u8,
                    (((src[1] as u32 * base_a + 127) / 255).min(sa)) as u8,
                    (((src[2] as u32 * base_a + 127) / 255).min(sa)) as u8,
                )
            } else {
                (
                    ((src[0] as u32 * sa + 127) / 255) as u8,
                    ((src[1] as u32 * sa + 127) / 255) as u8,
                    ((src[2] as u32 * sa + 127) / 255) as u8,
                )
            };
            let off = (y as usize * stride + x as usize) * 4;
            if let Some(dst) = dst_data.get_mut(off..off + 4) {
                blend_premul_over(dst, [sr, sg, sb, sa as u8]);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn blend_subpixel_glyph(
    dst_data: &mut [u8],
    dst_w: i32,
    gx: i32,
    gy: i32,
    gw: i32,
    gh: i32,
    data: &[u8],
    color: Color,
    clip: Rect,
) {
    let glyph_rect = Rect::new(gx, gy, gw, gh);
    let target = intersect_rect(glyph_rect, clip);
    if target.is_empty() || dst_w <= 0 {
        return;
    }
    let stride = dst_w as usize;
    let g_stride = gw as usize * 4;
    let base_alpha = color.a as u32;

    for y in target.y..target.bottom() {
        let sy = (y - gy) as usize;
        for x in target.x..target.right() {
            let sx = (x - gx) as usize * 4;
            let Some(px) = data.get(sy * g_stride + sx..sy * g_stride + sx + 3) else {
                continue;
            };
            let cov = (px[0] as u32 + px[1] as u32 + px[2] as u32) / 3;
            if cov == 0 {
                continue;
            }
            let sa = (cov * base_alpha + 127) / 255;
            if sa == 0 {
                continue;
            }
            let sr = ((color.r as u32 * sa + 127) / 255) as u8;
            let sg = ((color.g as u32 * sa + 127) / 255) as u8;
            let sb = ((color.b as u32 * sa + 127) / 255) as u8;
            let off = (y as usize * stride + x as usize) * 4;
            if let Some(dst) = dst_data.get_mut(off..off + 4) {
                blend_premul_over(dst, [sr, sg, sb, sa as u8]);
            }
        }
    }
}

#[inline]
fn blend_premul_over(dst: &mut [u8], src: [u8; 4]) {
    let sa = src[3] as u32;
    if sa == 0 {
        return;
    }
    if sa == 255 {
        dst[0] = src[0];
        dst[1] = src[1];
        dst[2] = src[2];
        dst[3] = 255;
        return;
    }
    let inv = 255 - sa;
    dst[0] = (src[0] as u32 + (dst[0] as u32 * inv + 127) / 255).min(255) as u8;
    dst[1] = (src[1] as u32 + (dst[1] as u32 * inv + 127) / 255).min(255) as u8;
    dst[2] = (src[2] as u32 + (dst[2] as u32 * inv + 127) / 255).min(255) as u8;
    dst[3] = (sa + (dst[3] as u32 * inv + 127) / 255).min(255) as u8;
}

#[inline]
fn to_premul_rgba(c: Color) -> [u8; 4] {
    if c.a == 0xFF {
        return [c.r, c.g, c.b, 0xFF];
    }
    let a = c.a as u32;
    [
        ((c.r as u32 * a + 127) / 255) as u8,
        ((c.g as u32 * a + 127) / 255) as u8,
        ((c.b as u32 * a + 127) / 255) as u8,
        c.a,
    ]
}

#[inline]
pub(crate) fn to_skia_color(c: Color) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba8(c.r, c.g, c.b, c.a)
}

#[inline]
pub(crate) fn copy_rgba_to_bgra(src: &[u8], dst: &mut [u8]) {
    for (s, d) in src
        .as_chunks::<4>()
        .0
        .iter()
        .zip(dst.as_chunks_mut::<4>().0.iter_mut())
    {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
}

#[inline]
pub(crate) fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x1 = a.x.max(b.x);
    let y1 = a.y.max(b.y);
    let x2 = a.right().min(b.right());
    let y2 = a.bottom().min(b.bottom());
    if x2 <= x1 || y2 <= y1 {
        Rect::ZERO
    } else {
        Rect::new(x1, y1, x2 - x1, y2 - y1)
    }
}

fn format_shield_count(count: u32) -> String {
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
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::theme::{all_themes, theme_by_id, ThemeId};
    use crate::ui::layout::compute_layout;

    #[test]
    fn chrome_renderer_produces_bgra_frame_for_all_eight_themes() {
        let mut renderer = ChromeRenderer::new();
        let tab_ids = [1u64, 2, 3];
        let ws_ids = [1u64, 2, 3];
        let layout = compute_layout(1280, 720, 1.0, true, false, Some(0.5), &tab_ids, 0, &ws_ids);

        for theme in all_themes() {
            let state = ChromeRenderState::sample(theme, &layout);
            let buf = renderer.render_to_bgra(1280, 720, &state);
            assert_eq!(
                buf.len(),
                1280 * 720 * 4,
                "wrong BGRA buffer size for {}",
                theme.name
            );

            let mut unique_colors = HashSet::new();
            for px in buf.as_chunks::<4>().0 {
                assert_eq!(
                    px[3], 255,
                    "pixel must be opaque after base theme.bg fill for {}",
                    theme.name
                );
                unique_colors.insert((px[0], px[1], px[2]));
            }
            assert!(
                unique_colors.len() >= 12,
                "{} rendered too few distinct colors ({}) — likely blank fill",
                theme.name,
                unique_colors.len()
            );
        }
    }

    #[test]
    fn chrome_renderer_handles_zero_tiny_fullscreen_hover_and_url_edit() {
        let mut renderer = ChromeRenderer::new();
        let theme = theme_by_id(ThemeId::OledCarbon);
        let tab_ids = [1u64, 2, 3];
        let ws_ids = [1u64, 2, 3];

        // 0x0 returns empty slice safely.
        let layout_zero = compute_layout(0, 0, 1.0, false, false, None, &tab_ids, 0, &ws_ids);
        let state_zero = ChromeRenderState::sample(theme, &layout_zero);
        assert!(renderer.render_to_bgra(0, 0, &state_zero).is_empty());

        // Tiny sizes never panic.
        for (w, h) in [(1u32, 1u32), (16, 16), (64, 40)] {
            let layout = compute_layout(
                w as i32,
                h as i32,
                1.0,
                true,
                false,
                None,
                &tab_ids,
                0,
                &ws_ids,
            );
            let state = ChromeRenderState::sample(theme, &layout);
            let buf = renderer.render_to_bgra(w, h, &state);
            assert_eq!(buf.len(), (w * h * 4) as usize);
        }

        // Fullscreen with split view renders cleanly.
        let layout_fs = compute_layout(800, 600, 1.25, false, true, Some(0.45), &tab_ids, 0, &ws_ids);
        let state_fs = ChromeRenderState::sample(theme, &layout_fs);
        let buf_fs = renderer.render_to_bgra(800, 600, &state_fs);
        assert_eq!(buf_fs.len(), 800 * 600 * 4);

        // WinClose hover renders red #EF4444 in Win32 BGRA byte order [0x44, 0x44, 0xEF, 0xFF].
        let layout = compute_layout(1024, 640, 1.0, true, false, Some(0.5), &tab_ids, 0, &ws_ids);
        let mut hover_state = ChromeRenderState::sample(theme, &layout);
        hover_state.hovered_target = HitTarget::WinClose;
        hover_state.is_private = true;
        hover_state.adblock_paused_on_site = true;
        let buf_hover = renderer.render_to_bgra(1024, 640, &hover_state);
        let close_x = (layout.win_close_btn.x + 2) as usize;
        let close_y = (layout.win_close_btn.y + 2) as usize;
        let offset = (close_y * 1024 + close_x) * 4;
        assert_eq!(
            &buf_hover[offset..offset + 4],
            &[0x44, 0x44, 0xEF, 0xFF],
            "WinClose hover pixel must be #EF4444 in BGRA order"
        );

        // url_edit_active suppresses double-drawn URL text and draws accent focus ring.
        let mut normal_state = ChromeRenderState::sample(theme, &layout);
        normal_state.url_edit_active = false;
        let buf_normal = renderer.render_to_bgra(1024, 640, &normal_state).to_vec();

        let mut edit_state = ChromeRenderState::sample(theme, &layout);
        edit_state.url_edit_active = true;
        let buf_edit = renderer.render_to_bgra(1024, 640, &edit_state);
        assert_ne!(buf_normal.as_slice(), buf_edit);

        // Verify heavily scrolled tabs stay clipped inside tab_list_clip without panicking.
        let many_tabs: Vec<TabId> = (1..=30).collect();
        let layout_scroll =
            compute_layout(1024, 360, 1.0, true, false, None, &many_tabs, 120, &ws_ids);
        let state_scroll = ChromeRenderState::sample(theme, &layout_scroll);
        assert_eq!(
            renderer.render_to_bgra(1024, 360, &state_scroll).len(),
            1024 * 360 * 4
        );

        // Verify pub(crate) text helper clips cleanly across Left/Right alignment and out-of-bounds rects.
        let mut scratch = tiny_skia::Pixmap::new(64, 24).unwrap();
        scratch.fill(to_skia_color(theme.surface));
        let before = scratch.data().to_vec();
        renderer.draw_text_line(
            &mut scratch.as_mut(),
            "Şekerleme Tarifi — İstanbul",
            Rect::new(-10, 2, 100, 20),
            12.0,
            theme.fg,
            false,
            false,
            TextAlign::Left,
            Rect::new(4, 2, 48, 18),
        );
        assert_ne!(scratch.data(), before.as_slice());

        let mut scratch_right = tiny_skia::Pixmap::new(64, 24).unwrap();
        scratch_right.fill(to_skia_color(theme.surface));
        let before_right = scratch_right.data().to_vec();
        renderer.draw_text_line(
            &mut scratch_right.as_mut(),
            "42",
            Rect::new(4, 2, 56, 20),
            11.0,
            theme.fg,
            true,
            false,
            TextAlign::Right,
            Rect::new(4, 2, 56, 20),
        );
        assert_ne!(scratch_right.data(), before_right.as_slice());

        // Buffer reuse check: same dimensions work identically on repeat calls.
        assert_eq!(
            renderer.render_to_bgra(1024, 360, &state_scroll).len(),
            1024 * 360 * 4
        );
    }

    #[test]
    fn shield_count_formatting_stays_compact() {
        assert_eq!(format_shield_count(0), "0");
        assert_eq!(format_shield_count(42), "42");
        assert_eq!(format_shield_count(999), "999");
        assert_eq!(format_shield_count(1_250), "1.2k");
        assert_eq!(format_shield_count(12_345), "12k");
        assert_eq!(format_shield_count(1_500_000), "1M");
        assert_eq!(format_shield_count(9_999_999), "9M");
        assert_eq!(format_shield_count(10_000_000), "9M+");
        assert_eq!(format_shield_count(u32::MAX), "9M+");
    }

    #[test]
    fn regression_viewport_border_and_split_outline_render_outside_webview_rect() {
        let mut renderer = ChromeRenderer::new();
        let theme = theme_by_id(ThemeId::OledCarbon);
        let tab_ids = [1u64, 2, 3];
        let ws_ids = [1u64, 2, 3];
        let layout = compute_layout(1280, 720, 1.0, true, false, Some(0.5), &tab_ids, 0, &ws_ids);
        let mut state = ChromeRenderState::sample(theme, &layout);
        state.split_focused_pane = Some(SplitPane::Left);
        let buf = renderer.render_to_bgra(1280, 720, &state);
        let px_at = |x: i32, y: i32| -> [u8; 4] {
            let off = (y as usize * 1280 + x as usize) * 4;
            [buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]
        };
        let to_bgra = |c: Color| -> [u8; 4] { [c.b, c.g, c.r, c.a] };

        let surface_bgra = to_bgra(theme.surface);
        let p = layout.primary_webview;
        let mid_x = p.x + p.w / 2;
        let mid_y = p.y + p.h / 2;

        // 1 px border outside all 4 edges must be painted in the 6 px gutter (not surface).
        assert_ne!(px_at(p.x - 1, mid_y), surface_bgra, "left border missing");
        assert_ne!(px_at(p.right(), mid_y), surface_bgra, "right border missing");
        assert_ne!(px_at(mid_x, p.y - 1), surface_bgra, "top border missing");
        assert_ne!(px_at(mid_x, p.bottom()), surface_bgra, "bottom border missing");

        // Focused Split View accent bar sits cleanly above the top border in the gutter.
        assert_eq!(
            px_at(mid_x, p.y - 2),
            to_bgra(theme.accent),
            "focused split top indicator must sit outside viewport"
        );
    }

    #[test]
    fn regression_shield_pill_renders_k_and_m_counts_in_widened_slot() {
        let mut renderer = ChromeRenderer::new();
        let theme = theme_by_id(ThemeId::MidnightShield);
        let tab_ids = [1u64, 2, 3];
        let ws_ids = [1u64, 2, 3];
        let layout = compute_layout(1280, 720, 1.0, true, false, None, &tab_ids, 0, &ws_ids);
        assert_eq!(layout.shield_btn.w, 58);

        let mut base_state = ChromeRenderState::sample(theme, &layout);
        base_state.shield_count = 0;
        let frame_0 = renderer.render_to_bgra(1280, 720, &base_state).to_vec();

        let mut k_state = ChromeRenderState::sample(theme, &layout);
        k_state.shield_count = 1_250;
        let frame_k = renderer.render_to_bgra(1280, 720, &k_state).to_vec();

        let mut m_state = ChromeRenderState::sample(theme, &layout);
        m_state.shield_count = 1_500_000;
        let frame_m = renderer.render_to_bgra(1280, 720, &m_state).to_vec();

        assert_ne!(frame_0, frame_k);
        assert_ne!(frame_k, frame_m);
    }

    #[test]
    fn regression_blend_color_glyph_respects_premultiplied_vs_straight_rgba() {
        let clip = Rect::new(0, 0, 4, 4);
        #[derive(Debug)]
        #[allow(dead_code)]
        enum MockSource {
            ColorOutline(u16),
            ColorBitmap(u16),
            Outline,
        }
        assert!(is_color_outline_source(&MockSource::ColorOutline(0)));
        assert!(!is_color_outline_source(&MockSource::ColorBitmap(0)));
        assert!(!is_color_outline_source(&MockSource::Outline));

        // Premultiplied source: [128, 0, 0, 128] over opaque black should stay R=128 (no double premul!).
        let mut dst_premul = [0u8, 0, 0, 255];
        blend_color_glyph(&mut dst_premul, 1, 0, 0, 1, 1, &[128, 0, 0, 128], 255, true, clip);
        assert_eq!(dst_premul, [128, 0, 0, 255]);

        // Straight-RGBA bitmap source: [255, 0, 0, 128] over opaque black should premultiply to R=128.
        let mut dst_straight = [0u8, 0, 0, 255];
        blend_color_glyph(
            &mut dst_straight,
            1,
            0,
            0,
            1,
            1,
            &[255, 0, 0, 128],
            255,
            false,
            clip,
        );
        assert_eq!(dst_straight, [128, 0, 0, 255]);
    }

    #[test]
    fn regression_partially_scrolled_tab_slides_cleanly_without_squishing() {
        let mut renderer = ChromeRenderer::new();
        let theme = theme_by_id(ThemeId::OledCarbon);
        let tab_ids: Vec<TabId> = (1..=20).collect();
        let ws_ids = [1u64, 2, 3];

        // Unscrolled reference frame (tab 1 fully visible).
        let layout_full =
            compute_layout(1024, 360, 1.0, true, false, None, &tab_ids, 0, &ws_ids);
        let mut state_full = ChromeRenderState::sample(theme, &layout_full);
        state_full.active_tab_id = 1;
        let buf_full = renderer.render_to_bgra(1024, 360, &state_full).to_vec();

        // Scrolled by 17 px (half a 34 px tab row): tab 1 shows its bottom 17 px at clip.y.
        let layout_half =
            compute_layout(1024, 360, 1.0, true, false, None, &tab_ids, 17, &ws_ids);
        let mut state_half = ChromeRenderState::sample(theme, &layout_half);
        state_half.active_tab_id = 1;
        let buf_half = renderer.render_to_bgra(1024, 360, &state_half).to_vec();

        let clip = layout_half.tab_list_clip;
        let row_bytes = clip.w as usize * 4;
        // Compare bottom 17 rows of full tab 1 against top 17 rows of scrolled tab_list_clip.
        for dy in 0..17i32 {
            let full_y = (clip.y + 17 + dy) as usize;
            let half_y = (clip.y + dy) as usize;
            let full_off = (full_y * 1024 + clip.x as usize) * 4;
            let half_off = (half_y * 1024 + clip.x as usize) * 4;
            assert_eq!(
                &buf_half[half_off..half_off + row_bytes],
                &buf_full[full_off..full_off + row_bytes],
                "scrolled tab row dy={dy} squished/shifted instead of sliding"
            );
        }

        // Above clip.y inside left_rail must remain untouched surface color (no bleed).
        let surface_bgra = [theme.surface.b, theme.surface.g, theme.surface.r, 255];
        let above_y = (clip.y - 1) as usize;
        for x in clip.x..clip.right() {
            let off = (above_y * 1024 + x as usize) * 4;
            assert_eq!(&buf_half[off..off + 4], &surface_bgra);
        }
    }

    #[test]
    fn regression_split_state_unified_with_layout_and_font_size_clamps() {
        let mut renderer = ChromeRenderer::new();
        let theme = theme_by_id(ThemeId::NordicTeal);
        let tab_ids = [1u64, 2, 3];
        let ws_ids = [1u64, 2, 3];
        let layout_single =
            compute_layout(1024, 640, 1.0, true, false, None, &tab_ids, 0, &ws_ids);

        let mut s_none = ChromeRenderState::sample(theme, &layout_single);
        s_none.split_focused_pane = None;
        let frame_none = renderer.render_to_bgra(1024, 640, &s_none).to_vec();

        let mut s_stale_split = ChromeRenderState::sample(theme, &layout_single);
        s_stale_split.split_focused_pane = Some(SplitPane::Left);
        let frame_stale = renderer.render_to_bgra(1024, 640, &s_stale_split);

        assert_eq!(
            frame_none.as_slice(),
            frame_stale,
            "stale split_focused_pane with secondary_webview=None must not highlight SplitToggle or split tabs"
        );

        // Extreme/non-finite font sizes clamp safely to 6.0..=256.0 without panicking.
        let mut scratch = tiny_skia::Pixmap::new(64, 32).unwrap();
        let rect = Rect::new(0, 0, 64, 32);
        for size in [0.0f32, -10.0, f32::NAN, f32::INFINITY, 10_000.0] {
            renderer.draw_text_line(
                &mut scratch.as_mut(),
                "Test",
                rect,
                size,
                theme.fg,
                false,
                false,
                TextAlign::Left,
                rect,
            );
        }
    }

    fn encode_test_png(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
        let mut img = image::RgbaImage::new(width, height);
        for px in img.pixels_mut() {
            *px = image::Rgba(rgba);
        }
        let mut out = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .expect("encode test PNG");
        out
    }

    #[test]
    fn decode_favicon_pixmap_validates_limits_resizes_and_premultiplies() {
        let png = encode_test_png(64, 64, [0xFF, 0x00, 0x80, 0x80]);
        let pm = decode_favicon_pixmap(&png, 16).expect("valid PNG should decode");
        assert_eq!((pm.width(), pm.height()), (16, 16));
        for px in pm.pixels() {
            assert!(px.red() <= px.alpha());
            assert!(px.green() <= px.alpha());
            assert!(px.blue() <= px.alpha());
        }
        let center = pm.pixel(8, 8).unwrap();
        assert_eq!(center.alpha(), 0x80);
        assert_eq!(center.red(), 0x80);
        assert_eq!(center.green(), 0x00);

        // Reject oversized PNG (> 512px), corrupt bytes, empty bytes, and 0 target size.
        let oversized = encode_test_png(513, 16, [0xFF, 0x00, 0x00, 0xFF]);
        assert!(decode_favicon_pixmap(&oversized, 16).is_none());
        assert!(decode_favicon_pixmap(b"not a png", 16).is_none());
        assert!(decode_favicon_pixmap(b"", 16).is_none());
        assert!(decode_favicon_pixmap(&png, 0).is_none());
    }

    #[test]
    fn home_button_real_favicon_and_workspace_icons_render_properly() {
        let mut renderer = ChromeRenderer::new();
        let theme = theme_by_id(ThemeId::OledCarbon);
        let tab_ids = [1u64, 2, 3];
        let ws_ids = [1u64, 2, 3];
        let layout = compute_layout(1024, 640, 1.0, false, false, None, &tab_ids, 0, &ws_ids);

        // Home button renders and responds to hover.
        let base_state = ChromeRenderState::sample(theme, &layout);
        let base_buf = renderer.render_to_bgra(1024, 640, &base_state).to_vec();
        let mut home_hover = ChromeRenderState::sample(theme, &layout);
        home_hover.hovered_target = HitTarget::Home;
        let hover_buf = renderer.render_to_bgra(1024, 640, &home_hover).to_vec();
        let mut home_diff = 0usize;
        for y in layout.home_btn.y..layout.home_btn.bottom() {
            for x in layout.home_btn.x..layout.home_btn.right() {
                let off = (y as usize * 1024 + x as usize) * 4;
                if base_buf[off..off + 4] != hover_buf[off..off + 4] {
                    home_diff += 1;
                }
            }
        }
        assert!(home_diff > 0, "hovering Home button must repaint its rect");

        // Real bright magenta favicon renders visibly on tab 1 and dims on sleeping tab 3.
        let fav_png = encode_test_png(32, 32, [0xFF, 0x00, 0xFF, 0xFF]);
        let fav_pm = decode_favicon_pixmap(&fav_png, 15).expect("favicon pixmap");
        let mut fav_map = HashMap::new();
        fav_map.insert(1u64, fav_pm.clone());
        fav_map.insert(2u64, fav_pm.clone()); // pinned + playing_audio keeps favicon visible!
        fav_map.insert(3u64, fav_pm);

        let mut fav_state = ChromeRenderState::sample(theme, &layout);
        fav_state.tab_favicons = &fav_map;
        let fav_buf = renderer.render_to_bgra(1024, 640, &fav_state).to_vec();

        let count_magenta_in_tab = |buf: &[u8], tab_r: Rect| -> usize {
            let mut count = 0usize;
            for y in tab_r.y..tab_r.bottom() {
                for x in tab_r.x..tab_r.right() {
                    let off = (y as usize * 1024 + x as usize) * 4;
                    let [b, g, r, _] = [buf[off], buf[off + 1], buf[off + 2], buf[off + 3]];
                    if r > 200 && b > 200 && g < 60 {
                        count += 1;
                    }
                }
            }
            count
        };
        assert!(
            count_magenta_in_tab(&fav_buf, layout.tab_rects[0].1) > 40,
            "active tab must display real favicon"
        );
        assert!(
            count_magenta_in_tab(&fav_buf, layout.tab_rects[1].1) > 40,
            "pinned/audio tab must keep real favicon visible"
        );
        assert_eq!(
            count_magenta_in_tab(&fav_buf, layout.tab_rects[2].1),
            0,
            "sleeping tab favicon must be dimmed at 50% opacity"
        );

        // Workspace icon mapping check.
        assert_eq!(workspace_icon("Genel"), IconId::WsGeneral);
        assert_eq!(workspace_icon("Video / Flow"), IconId::WsVideo);
        assert_eq!(workspace_icon("Medya"), IconId::WsVideo);
        assert_eq!(workspace_icon("Oyun"), IconId::WsGame);
        assert_eq!(workspace_icon("Game Lab"), IconId::WsGame);
        assert_eq!(workspace_icon("Araştırma"), IconId::WsGeneral);
        assert_eq!(short_workspace_label("Video / Flow"), "Video");

        // anvil://home tab renders Home icon instead of favicon.
        let home_tabs = vec![TabState {
            id: 1,
            url: HOME_PAGE_URL.to_string(),
            title: "Anasayfa".to_string(),
            history: NavHistory::new(HOME_PAGE_URL),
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
            lifecycle: TabLifecycleState::Active,
            last_active_epoch_ms: 1,
        }];
        let mut home_tab_state = ChromeRenderState::sample(theme, &layout);
        home_tab_state.tabs = &home_tabs;
        home_tab_state.tab_favicons = &fav_map;
        let home_tab_buf = renderer.render_to_bgra(1024, 640, &home_tab_state);
        assert_eq!(
            count_magenta_in_tab(home_tab_buf, layout.tab_rects[0].1),
            0,
            "anvil://home tab must show Home icon instead of favicon"
        );
    }

    #[test]
    fn top_tabs_and_password_key_button_render_for_all_eight_themes() {
        use crate::config::TabBarPosition;
        use crate::ui::layout::{compute_layout_with_options, LayoutOptions};

        let mut renderer = ChromeRenderer::new();
        let tab_ids = [1u64, 2, 3];
        let ws_ids = [1u64, 2, 3];
        let opts = LayoutOptions {
            tab_bar_position: TabBarPosition::Top,
            show_home_button: true,
            show_ram_pill: true,
            show_workspaces: true,
            show_passwords_btn: true,
            sidebar_width_override_logical: None,
        };
        let layout = compute_layout_with_options(
            1280,
            720,
            1.0,
            false,
            false,
            Some(0.5),
            &tab_ids,
            0,
            &ws_ids,
            opts,
        );
        assert!(layout.is_top_tabs);

        let fav_png = encode_test_png(32, 32, [0xFF, 0x00, 0xFF, 0xFF]);
        let fav_pm = decode_favicon_pixmap(&fav_png, 14).unwrap();
        let mut fav_map = HashMap::new();
        fav_map.insert(1u64, fav_pm);

        for theme in all_themes() {
            let mut state = ChromeRenderState::sample(theme, &layout);
            state.tab_favicons = &fav_map;
            state.password_match_count = 2;
            let buf = renderer.render_to_bgra(1280, 720, &state);
            assert_eq!(buf.len(), 1280 * 720 * 4);
            let mut unique_colors = HashSet::new();
            for px in buf.as_chunks::<4>().0 {
                assert_eq!(px[3], 255);
                unique_colors.insert((px[0], px[1], px[2]));
            }
            assert!(
                unique_colors.len() >= 16,
                "top tabs rendered too few colors for {}",
                theme.name
            );
        }

        // Verify password badge visibly changes passwords_btn pixels vs count=0.
        let theme = theme_by_id(ThemeId::OledCarbon);
        let mut s0 = ChromeRenderState::sample(theme, &layout);
        s0.password_match_count = 0;
        let b0 = renderer.render_to_bgra(1280, 720, &s0).to_vec();

        let mut s3 = ChromeRenderState::sample(theme, &layout);
        s3.password_match_count = 3;
        let b3 = renderer.render_to_bgra(1280, 720, &s3);

        let mut diff = 0usize;
        for y in layout.passwords_btn.y..layout.passwords_btn.bottom() {
            for x in layout.passwords_btn.x..layout.passwords_btn.right() {
                let off = (y as usize * 1280 + x as usize) * 4;
                if b0[off..off + 4] != b3[off..off + 4] {
                    diff += 1;
                }
            }
        }
        assert!(diff > 0, "password_match_count > 0 must highlight key button");

        // Verify top tabs overflow scroll renders cleanly without panicking.
        let many: Vec<TabId> = (1..=20).collect();
        let scroll_layout = compute_layout_with_options(
            900,
            600,
            1.25,
            false,
            false,
            None,
            &many,
            180,
            &ws_ids,
            opts,
        );
        let scroll_state = ChromeRenderState::sample(theme, &scroll_layout);
        assert_eq!(
            renderer.render_to_bgra(900, 600, &scroll_state).len(),
            900 * 600 * 4
        );
    }

    #[test]
    fn liquid_glass_and_aurora_glass_render_sheen_glow_and_url_focus_halo() {
        let mut renderer = ChromeRenderer::new();
        let tab_ids = [1u64, 2, 3];
        let ws_ids = [1u64, 2, 3];
        let layout = compute_layout(1280, 720, 1.0, false, false, None, &tab_ids, 0, &ws_ids);

        for tid in [ThemeId::LiquidGlass, ThemeId::AuroraGlass] {
            let theme = theme_by_id(tid);
            assert!(theme.uses_mica);
            let mut rest = ChromeRenderState::sample(theme, &layout);
            rest.url_edit_active = false;
            let rest_buf = renderer.render_to_bgra(1280, 720, &rest).to_vec();

            // Left rail vertical gradient + radial ambient glow means top & bottom empty rail rows differ.
            let sample_x = (layout.left_rail.x + 12) as usize;
            let top_y = (layout.left_rail.y + 4) as usize;
            let bot_y = (layout.tab_list_clip.bottom() - 8) as usize;
            let px = |buf: &[u8], x: usize, y: usize| {
                let o = (y * 1280 + x) * 4;
                [buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]
            };
            assert_ne!(
                px(&rest_buf, sample_x, top_y),
                px(&rest_buf, sample_x, bot_y),
                "{} left rail must show glass sheen / ambient glow modulation",
                theme.name
            );

            // Focused URL box draws a 2-ring outer halo outside `url_box` inside `top_bar`.
            let mut focused = ChromeRenderState::sample(theme, &layout);
            focused.url_edit_active = true;
            let focused_buf = renderer.render_to_bgra(1280, 720, &focused);
            let halo_x = (layout.url_box.x + layout.url_box.w / 2) as usize;
            let halo_y = (layout.url_box.y - 2) as usize;
            assert_ne!(
                px(&rest_buf, halo_x, halo_y),
                px(focused_buf, halo_x, halo_y),
                "{} url_edit_active must paint outer luminous accent halo",
                theme.name
            );
        }
    }

    #[test]
    fn chrome_motion_snapshot_modulates_hover_focus_indicator_and_labels() {
        let mut renderer = ChromeRenderer::new();
        let theme = theme_by_id(ThemeId::LiquidGlass);
        let tab_ids = [1u64, 2, 3];
        let ws_ids = [1u64, 2, 3];
        let layout = compute_layout(1280, 720, 1.0, true, false, None, &tab_ids, 0, &ws_ids);

        // Gliding active tab indicator moves accent bar vertically to requested center Y.
        let mut glide = ChromeRenderState::sample(theme, &layout);
        glide.active_tab_id = 1;
        glide.motion.active_tab_indicator_pos = Some((layout.tab_rects[2].1.y + 17) as f32);
        let glide_buf = renderer.render_to_bgra(1280, 720, &glide).to_vec();
        let px = |buf: &[u8], x: i32, y: i32| {
            let o = (y as usize * 1280 + x as usize) * 4;
            [buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]
        };
        let bar_x = layout.tab_list_clip.x + 1;
        let bar_y_tab3 = layout.tab_rects[2].1.y + 17;
        assert_eq!(
            px(&glide_buf, bar_x, bar_y_tab3),
            [theme.accent.b, theme.accent.g, theme.accent.r, 255]
        );

        // Hover alpha modulates hovered button pixels smoothly between 0.0 and 1.0.
        let mut h0 = ChromeRenderState::sample(theme, &layout);
        h0.hovered_target = HitTarget::Reload;
        h0.motion.hover_alpha = 0.0;
        let b_h0 = renderer.render_to_bgra(1280, 720, &h0).to_vec();

        let mut h1 = ChromeRenderState::sample(theme, &layout);
        h1.hovered_target = HitTarget::Reload;
        h1.motion.hover_alpha = 1.0;
        let b_h1 = renderer.render_to_bgra(1280, 720, &h1).to_vec();
        assert_ne!(b_h0, b_h1);

        // Sidebar label alpha = 0 hides expanded tab titles cleanly.
        let mut l0 = ChromeRenderState::sample(theme, &layout);
        l0.motion.sidebar_label_alpha = 0.0;
        let b_l0 = renderer.render_to_bgra(1280, 720, &l0).to_vec();
        let mut l1 = ChromeRenderState::sample(theme, &layout);
        l1.motion.sidebar_label_alpha = 1.0;
        let b_l1 = renderer.render_to_bgra(1280, 720, &l1).to_vec();
        assert_ne!(b_l0, b_l1);

        // Mid URL focus alpha renders softer halo than full 1.0.
        let mut f_mid = ChromeRenderState::sample(theme, &layout);
        f_mid.url_edit_active = true;
        f_mid.motion.url_focus_alpha = 0.35;
        let b_fmid = renderer.render_to_bgra(1280, 720, &f_mid).to_vec();
        let mut f_full = ChromeRenderState::sample(theme, &layout);
        f_full.url_edit_active = true;
        f_full.motion.url_focus_alpha = 1.0;
        let b_ffull = renderer.render_to_bgra(1280, 720, &f_full).to_vec();
        let hx = layout.url_box.x + layout.url_box.w / 2;
        let hy = layout.url_box.y - 2;
        assert_ne!(px(&b_fmid, hx, hy), px(&b_ffull, hx, hy));
    }
}
