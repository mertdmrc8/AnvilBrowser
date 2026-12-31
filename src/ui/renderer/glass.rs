

use crate::session::SplitPane;
use crate::theme::{Color, ThemeTokens};
use crate::ui::anim::ChromeMotionSnapshot;
use crate::ui::icons::{IconCache, IconId};
use crate::ui::layout::{
    ChromeLayout, HitTarget, Rect,
};


use super::*;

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
            tab_groups: &[],
            workspaces: sample_workspaces(),
            active_workspace_id: 1,
            audio_workspace_ids: &[],
            active_tab_id: 1,
            dragging_tab_id: None,
            drag_insert_slot: None,
            drag_hover_workspace: None,
            tab_drag_hover_bookmarks_bar: false,
            tab_drag_hover_bookmark_folder: None,
            drag_detach_ready: false,
            drag_merge_ready: false,
            external_tab_drop_target: false,
            tab_favicons: empty_favicons(),
            bookmark_bar_entries: &[],
            bookmark_drag_source_idx: None,
            bookmark_drag_insert_x: None,
            bookmark_drag_hover_folder: None,
            domain_favicons: empty_domain_favicons(),
            split_focused_pane: layout.secondary_webview.map(|_| SplitPane::Left),
            url_display: "https://example.com/istanbul/şekerleme",
            url_edit_active: false,
            is_https: true,
            is_bookmarked: false,
            is_reader_mode: false,
            media_hub_playing_count: 0,
            shield_count: 42,
            password_match_count: 0,
            adblock_paused_on_site: false,
            adblock_enabled: true,
            ram_mb: 184,
            hovered_target: HitTarget::None,
            sidebar_expanded: layout.left_rail.w > 80,
            is_private: false,
            motion: ChromeMotionSnapshot::default(),
            can_go_back: true,
            can_go_forward: true,
            is_loading: false,
            loading_progress: 0.0,
            loading_bar_alpha: 0.0,
            tls_error: false,
            is_insecure_http: false,
            is_maximized: false,
            status_text: "",
            zoom_percent: 100,
            default_zoom_percent: 100,
            active_downloads_count: 0,
            download_progress_pct: None,
            downloads_indeterminate: false,
            downloads_completed_dot: false,
            downloads_anim_phase: 0.0,
            game_flow_mode: false,
            split_titles: None,
            tab_scroll_offset: 0,
            transparent_glass_backdrop: false,
        }
    }
}

pub(super) fn mix_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    let ch = |x: u8, y: u8| -> u8 {
        (x as f32 * inv + y as f32 * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color::rgba(ch(a.r, b.r), ch(a.g, b.g), ch(a.b, b.b), 0xFF)
}

pub(super) fn scale_alpha(c: Color, factor: f32) -> Color {
    let a = ((c.a as f32 * factor).round()).clamp(0.0, 255.0) as u8;
    Color::rgba(c.r, c.g, c.b, a)
}

pub(super) fn effective_url_focus_alpha(state: &ChromeRenderState<'_>) -> f32 {
    if state.url_edit_active && state.motion.url_focus_alpha <= 0.001 {
        1.0
    } else {
        state.motion.url_focus_alpha.clamp(0.0, 1.0)
    }
}

pub(super) fn mix_color_alpha(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    let ch = |x: u8, y: u8| -> u8 {
        (x as f32 * inv + y as f32 * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color::rgba(ch(a.r, b.r), ch(a.g, b.g), ch(a.b, b.b), ch(a.a, b.a))
}

pub(super) fn pill_sheen(base: Color, pal: &ChromePalette, lift: f32) -> (Color, Color) {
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


#[allow(clippy::too_many_arguments)]
pub(super) fn draw_icon_button(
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
    draw_icon_button_ex(
        pm,
        rect,
        icon_id,
        icon_sz,
        hovered,
        active,
        true,
        hover_alpha,
        theme,
        pal,
        radius,
        clip,
        icons,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_icon_button_ex(
    pm: &mut tiny_skia::PixmapMut<'_>,
    rect: Rect,
    icon_id: IconId,
    icon_sz: u32,
    hovered: bool,
    active: bool,
    enabled: bool,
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
    if enabled && active {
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
    } else if enabled && hovered {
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
    let tint = if !enabled {
        theme.muted_fg
    } else if active {
        theme.accent
    } else if hovered {
        mix_color(theme.muted_fg, theme.fg, ha)
    } else {
        theme.muted_fg
    };
    let opacity = if enabled { 1.0 } else { 0.35 };
    let ix = rect.x + (rect.w - icon_sz as i32) / 2;
    let iy = rect.y + (rect.h - icon_sz as i32) / 2;
    draw_icon(pm, icons, icon_id, icon_sz, tint, ix, iy, clip, opacity);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_window_button(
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
pub(super) fn draw_icon(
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
    let eff_alpha = if opacity.is_finite() {
        ((tint.a as f32 * opacity.clamp(0.0, 1.0)).round()).clamp(0.0, 255.0) as u8
    } else {
        tint.a
    };
    if eff_alpha == 0 {
        return;
    }
    let Some(mask) = icons.get_mask(id, size_px) else {
        return;
    };
    let pm_rect = Rect::new(0, 0, pm.width() as i32, pm.height() as i32);
    let eff_clip = intersect_rect(clip, pm_rect);
    if eff_clip.is_empty() {
        return;
    }
    let pm_w = pm.width() as i32;
    let tinted = Color::rgba(tint.r, tint.g, tint.b, eff_alpha);
    blend_mask_glyph(
        pm.data_mut(),
        pm_w,
        dst_x,
        dst_y,
        mask.size as i32,
        mask.size as i32,
        &mask.alpha,
        tinted,
        eff_clip,
    );
}

pub(super) fn workspace_icon(name: &str) -> IconId {
    let lower = crate::storage::fold_tr_unicode(name);
    if lower.contains("video") || lower.contains("flow") || lower.contains("medya") {
        IconId::WsVideo
    } else if lower.contains("oyun") || lower.contains("game") {
        IconId::WsGame
    } else {
        IconId::WsGeneral
    }
}

pub(super) fn short_workspace_label(name: &str) -> &str {
    let trimmed = name.trim();
    let head = trimmed.split('/').next().unwrap_or(trimmed).trim();
    if head.is_empty() {
        trimmed
    } else {
        head
    }
}

pub(super) fn blit_favicon_clipped(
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

pub(super) fn unclipped_row_rect(clipped: Rect, clip: Rect, full_h: i32) -> Rect {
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

pub(super) fn unclipped_col_rect(clipped: Rect, clip: Rect, full_w: i32, full_h: i32) -> Rect {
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
pub(super) fn draw_glass_pill(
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
pub(super) fn draw_glass_pill_clipped(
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

pub(super) fn fill_rounded_rect_linear_v(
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

pub(super) fn fill_rect_linear_v(
    pm: &mut tiny_skia::PixmapMut<'_>,
    rect: Rect,
    top_color: Color,
    bot_color: Color,
) {
    fill_rect_linear_v_mode(pm, rect, top_color, bot_color, false);
}

pub(super) fn fill_rect_linear_v_mode(
    pm: &mut tiny_skia::PixmapMut<'_>,
    rect: Rect,
    top_color: Color,
    bot_color: Color,
    source_atop: bool,
) {
    if rect.is_empty() || (top_color.a == 0 && bot_color.a == 0) {
        return;
    }
    if !source_atop && top_color == bot_color {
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
        blend_mode: if source_atop {
            tiny_skia::BlendMode::SourceAtop
        } else {
            tiny_skia::BlendMode::SourceOver
        },
        ..tiny_skia::Paint::default()
    };
    pm.fill_rect(skia_rect, &paint, tiny_skia::Transform::identity(), None);
}

pub(super) fn fill_rect_linear_h_mode(
    pm: &mut tiny_skia::PixmapMut<'_>,
    rect: Rect,
    left_color: Color,
    right_color: Color,
    source_atop: bool,
) {
    if rect.is_empty() || (left_color.a == 0 && right_color.a == 0) {
        return;
    }
    let Some(skia_rect) =
        tiny_skia::Rect::from_xywh(rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32)
    else {
        return;
    };
    let Some(shader) = tiny_skia::LinearGradient::new(
        tiny_skia::Point::from_xy(rect.x as f32, rect.y as f32),
        tiny_skia::Point::from_xy(rect.right() as f32, rect.y as f32),
        vec![
            tiny_skia::GradientStop::new(0.0, to_skia_color(left_color)),
            tiny_skia::GradientStop::new(1.0, to_skia_color(right_color)),
        ],
        tiny_skia::SpreadMode::Pad,
        tiny_skia::Transform::identity(),
    ) else {
        return;
    };
    let paint = tiny_skia::Paint {
        shader,
        anti_alias: false,
        blend_mode: if source_atop {
            tiny_skia::BlendMode::SourceAtop
        } else {
            tiny_skia::BlendMode::SourceOver
        },
        ..tiny_skia::Paint::default()
    };
    pm.fill_rect(skia_rect, &paint, tiny_skia::Transform::identity(), None);
}

pub(super) fn fill_radial_glow_mode(
    pm: &mut tiny_skia::PixmapMut<'_>,
    clip_rect: Rect,
    cx: f32,
    cy: f32,
    radius: f32,
    inner_color: Color,
    source_atop: bool,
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
        blend_mode: if source_atop {
            tiny_skia::BlendMode::SourceAtop
        } else {
            tiny_skia::BlendMode::SourceOver
        },
        ..tiny_skia::Paint::default()
    };
    pm.fill_rect(skia_rect, &paint, tiny_skia::Transform::identity(), None);
}

pub(super) fn draw_specular_top_edge(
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

pub(super) fn draw_hline_clipped(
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

pub(super) fn draw_rounded_rect_clipped(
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

pub(super) fn draw_dashed_rounded_rect_clipped(
    pixmap: &mut tiny_skia::PixmapMut<'_>,
    rect: Rect,
    radius: f32,
    fill: Option<Color>,
    stroke: (Color, f32, f32, f32),
    clip: Rect,
) {
    if rect.is_empty() || clip.is_empty() {
        return;
    }
    let pm_rect = Rect::new(0, 0, pixmap.width() as i32, pixmap.height() as i32);
    let visible = intersect_rect(intersect_rect(rect, clip), pm_rect);
    if visible.is_empty() {
        return;
    }
    let draw_into = |target: &mut tiny_skia::PixmapMut<'_>, r: Rect| {
        if let Some(fill_color) = fill {
            draw_rounded_rect(target, r, radius, Some(fill_color), None);
        }
        let (stroke_color, stroke_w, dash_on, dash_off) = stroke;
        let sw = if stroke_w.is_finite() {
            stroke_w.max(0.5)
        } else {
            1.5
        };
        if stroke_color.a > 0 && r.w as f32 > sw && r.h as f32 > sw {
            let inset = sw * 0.5;
            if let Some(path) = build_rounded_rect_path(
                r.x as f32 + inset,
                r.y as f32 + inset,
                r.w as f32 - sw,
                r.h as f32 - sw,
                (radius - inset).max(0.0),
            ) {
                let mut paint = tiny_skia::Paint::default();
                paint.set_color(to_skia_color(stroke_color));
                paint.anti_alias = true;
                let dash = tiny_skia::StrokeDash::new(
                    vec![dash_on.max(1.0), dash_off.max(1.0)],
                    0.0,
                );
                let skia_stroke = tiny_skia::Stroke {
                    width: sw,
                    dash,
                    ..tiny_skia::Stroke::default()
                };
                target.stroke_path(
                    &path,
                    &paint,
                    &skia_stroke,
                    tiny_skia::Transform::identity(),
                    None,
                );
            }
        }
    };
    if rect.x >= clip.x
        && rect.y >= clip.y
        && rect.right() <= clip.right()
        && rect.bottom() <= clip.bottom()
    {
        draw_into(pixmap, rect);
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
    draw_into(&mut tmp.as_mut(), Rect::new(0, 0, rect.w, rect.h));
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

pub(crate) fn build_rounded_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<tiny_skia::Path> {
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


pub(super) fn to_premul_rgba(c: Color) -> [u8; 4] {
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

/// Overwrites pixels inside `rect` directly (no blending) with raw premultiplied RGBA bytes.
/// Used to reset only dirty chrome strips before partial repaints (including transparent glass).
pub(super) fn clear_rect_raw(pm: &mut tiny_skia::PixmapMut<'_>, rect: Rect, raw_rgba: [u8; 4]) {
    if rect.is_empty() {
        return;
    }
    let pm_rect = Rect::new(0, 0, pm.width() as i32, pm.height() as i32);
    let clipped = intersect_rect(rect, pm_rect);
    if clipped.is_empty() {
        return;
    }
    let pm_w = pm.width() as usize;
    let data = pm.data_mut();
    for y in clipped.y..clipped.bottom() {
        let row_start = (y as usize * pm_w + clipped.x as usize) * 4;
        let row_end = row_start + clipped.w as usize * 4;
        if raw_rgba == [0, 0, 0, 0] {
            data[row_start..row_end].fill(0);
        } else {
            for dst in data[row_start..row_end].as_chunks_mut::<4>().0 {
                *dst = raw_rgba;
            }
        }
    }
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

/// Swizzles RGBA -> BGRA strictly for rows/columns intersecting `dirty` in a `width`-wide surface.
pub(crate) fn copy_rgba_to_bgra_rect(src: &[u8], dst: &mut [u8], width: usize, dirty: Rect) {
    if width == 0 || dirty.is_empty() {
        return;
    }
    let x_start = dirty.x.max(0) as usize;
    let row_px = dirty.w.max(0) as usize;
    if row_px == 0 || x_start + row_px > width {
        return;
    }
    let row_bytes = row_px * 4;
    for y in dirty.y.max(0)..dirty.bottom() {
        let off = (y as usize * width + x_start) * 4;
        let end = off + row_bytes;
        if end > src.len() || end > dst.len() {
            break;
        }
        copy_rgba_to_bgra(&src[off..end], &mut dst[off..end]);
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

