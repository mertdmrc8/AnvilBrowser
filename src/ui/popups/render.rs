use std::path::{Path, PathBuf};

use image::imageops::FilterType;

use crate::theme::{Color, ThemeTokens};
use crate::ui::icons::IconId;
use crate::ui::layout::{scale_px, Rect};
use crate::ui::renderer::{
    copy_rgba_to_bgra, draw_rounded_rect, fill_rect, intersect_rect, to_skia_color,
    ChromeRenderer, TextAlign,
};

use super::layout::{build_popover_regions_with_scroll, safe_dpi};
use super::*;

pub(super) struct PopupRenderer {
    chrome: ChromeRenderer,
    pixmap: Option<tiny_skia::Pixmap>,
    clip_scratch: Option<tiny_skia::Pixmap>,
    bgra: Vec<u8>,
    preview_cache: Vec<(PreviewCacheKey, tiny_skia::Pixmap)>,
}

impl PopupRenderer {
    pub(super) fn new() -> Self {
        Self {
            chrome: ChromeRenderer::new(),
            pixmap: None,
            clip_scratch: None,
            bgra: Vec::new(),
            preview_cache: Vec::new(),
        }
    }

    fn ensure_pixmap(slot: &mut Option<tiny_skia::Pixmap>, width: u32, height: u32) -> bool {
        let needs_realloc = slot
            .as_ref()
            .is_none_or(|pm| pm.width() != width || pm.height() != height);
        if needs_realloc {
            *slot = tiny_skia::Pixmap::new(width, height);
        }
        slot.is_some()
    }

    fn copy_pixmap_to_bgra(
        pixmap: &tiny_skia::Pixmap,
        bgra: &mut Vec<u8>,
        byte_len: usize,
        out: &mut Vec<u8>,
    ) {
        if bgra.len() != byte_len {
            bgra.resize(byte_len, 0);
        }
        copy_rgba_to_bgra(pixmap.data(), bgra);
        if out.len() != byte_len {
            out.resize(byte_len, 0);
        }
        out.copy_from_slice(&bgra[..byte_len]);
    }
}

pub(super) fn draw_popover_glass_frame(
    pm: &mut tiny_skia::PixmapMut<'_>,
    full: Rect,
    radius: f32,
    theme: &ThemeTokens,
    pop_bg: Color,
    pop_border: Color,
) {
    pm.fill(to_skia_color(pop_bg));
    draw_rounded_rect(pm, full, radius, Some(pop_bg), None);

    let sheen_h = ((full.h as f32 * 0.36).round() as i32).clamp(16, 140).min(full.h);
    let max_alpha = if theme.is_swiss() {
        0u8
    } else if !theme.is_dark {
        0x52u8
    } else if theme.uses_mica {
        0x16u8
    } else {
        0x0Cu8
    };
    if sheen_h > 0 && max_alpha > 0 {
        let mut pb = tiny_skia::PathBuilder::new();
        let x = full.x as f32;
        let y = full.y as f32;
        let w = full.w as f32;
        let h = full.h as f32;
        let r = radius.clamp(0.0, w.min(h) * 0.5);
        let c = r * 0.552_284_8;
        let right = x + w;
        let bottom = y + h;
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
        if let Some(path) = pb.finish() {
            if let Some(grad) = tiny_skia::LinearGradient::new(
                tiny_skia::Point::from_xy(0.0, y),
                tiny_skia::Point::from_xy(0.0, y + sheen_h as f32),
                vec![
                    tiny_skia::GradientStop::new(0.0, tiny_skia::Color::from_rgba8(255, 255, 255, max_alpha)),
                    tiny_skia::GradientStop::new(1.0, tiny_skia::Color::from_rgba8(255, 255, 255, 0)),
                ],
                tiny_skia::SpreadMode::Pad,
                tiny_skia::Transform::identity(),
            ) {
                let paint = tiny_skia::Paint {
                    shader: grad,
                    anti_alias: true,
                    ..Default::default()
                };
                pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
            }
        }
    }

    let spec = theme.specular_top();
    let inset = (radius * 0.55).round() as i32;
    let spec_w = (full.w - 2 * inset).max(0);
    if spec_w > 0 && spec.a > 0 {
        fill_rect(pm, Rect::new(full.x + inset, full.y + 1, spec_w, 1), spec);
    }

    draw_rounded_rect(pm, full, radius, None, Some((pop_border, 1.0)));
}

/// Renders a crisp non-activating glass tooltip pill into an opaque top-down BGRA buffer.
pub fn render_tooltip_bgra(
    text: &str,
    theme: &ThemeTokens,
    dpi_scale: f32,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let mut out = Vec::new();
    render_tooltip_bgra_into(text, theme, dpi_scale, width, height, &mut out);
    out
}

pub(super) fn render_tooltip_bgra_into(
    text: &str,
    theme: &ThemeTokens,
    dpi_scale: f32,
    width: u32,
    height: u32,
    out: &mut Vec<u8>,
) {
    if width == 0 || height == 0 {
        out.clear();
        return;
    }
    let Some(byte_len) = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
    else {
        out.clear();
        return;
    };
    let dpi = safe_dpi(dpi_scale);
    let fallback = if theme.is_dark {
        Color::hex(0x000000)
    } else {
        Color::hex(0xFFFFFF)
    };
    let base_bg = theme.bg.opaque_over(fallback);
    let pop_bg = theme.pop_bg.opaque_over(base_bg);
    let pop_border = theme.pop_border.opaque_over(pop_bg);
    let full = Rect::new(0, 0, width as i32, height as i32);
    let tx = Rect::new(
        scale_px(8, dpi),
        0,
        (width as i32 - scale_px(16, dpi)).max(1),
        height as i32,
    );
    POPUP_RENDERER.with(|cell| {
        let Ok(mut r) = cell.try_borrow_mut() else {
            return;
        };
        let PopupRenderer {
            chrome,
            pixmap,
            bgra,
            ..
        } = &mut *r;
        if !PopupRenderer::ensure_pixmap(pixmap, width, height) {
            out.clear();
            return;
        }
        let Some(px_buf) = pixmap.as_mut() else {
            out.clear();
            return;
        };
        let mut pm = px_buf.as_mut();
        draw_popover_glass_frame(&mut pm, full, 7.0 * dpi, theme, pop_bg, pop_border);
        if let Some((line1, line2)) = text
            .split_once('\n')
            .filter(|(_, l2)| !l2.trim().is_empty())
        {
            let pad_y = scale_px(5, dpi);
            let avail_h = (height as i32 - 2 * pad_y).max(2);
            let top_h = (avail_h * 54 / 100).max(1);
            let bot_h = (avail_h - top_h).max(1);
            let r1 = Rect::new(tx.x, pad_y, tx.w, top_h);
            let r2 = Rect::new(tx.x, pad_y + top_h, tx.w, bot_h);
            chrome.draw_text_line(
                &mut pm,
                line1.trim(),
                r1,
                10.5 * dpi,
                theme.fg,
                false,
                true,
                TextAlign::Left,
                r1,
            );
            chrome.draw_text_line(
                &mut pm,
                line2.trim(),
                r2,
                9.5 * dpi,
                theme.muted_fg,
                false,
                false,
                TextAlign::Left,
                r2,
            );
        } else {
            let single = text.split_once('\n').map_or(text, |(l1, _)| l1).trim();
            chrome.draw_text_line(
                &mut pm,
                single,
                tx,
                10.5 * dpi,
                theme.fg,
                false,
                true,
                TextAlign::Center,
                tx,
            );
        }
        PopupRenderer::copy_pixmap_to_bgra(px_buf, bgra, byte_len, out);
    });
}

/// Renders the floating bottom-left hover link preview pill into an opaque top-down BGRA buffer.
pub fn render_status_pill_bgra(
    text: &str,
    theme: &ThemeTokens,
    dpi_scale: f32,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let mut out = Vec::new();
    render_status_pill_bgra_into(text, theme, dpi_scale, width, height, &mut out);
    out
}

pub(super) fn render_status_pill_bgra_into(
    text: &str,
    theme: &ThemeTokens,
    dpi_scale: f32,
    width: u32,
    height: u32,
    out: &mut Vec<u8>,
) {
    if width == 0 || height == 0 {
        out.clear();
        return;
    }
    let Some(byte_len) = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
    else {
        out.clear();
        return;
    };
    let dpi = safe_dpi(dpi_scale);
    let fallback = if theme.is_dark {
        Color::hex(0x000000)
    } else {
        Color::hex(0xFFFFFF)
    };
    let base_bg = theme.bg.opaque_over(fallback);
    let pop_bg = theme.pop_bg.opaque_over(base_bg);
    let pop_border = theme.pop_border.opaque_over(pop_bg);
    let full = Rect::new(0, 0, width as i32, height as i32);
    let radius = (theme.ctrl_radius * dpi).min(height as f32 * 0.5);
    let tx = Rect::new(
        scale_px(9, dpi),
        0,
        (width as i32 - scale_px(18, dpi)).max(1),
        height as i32,
    );
    let display: String = text.trim().chars().take(240).collect();
    POPUP_RENDERER.with(|cell| {
        let Ok(mut r) = cell.try_borrow_mut() else {
            return;
        };
        let PopupRenderer {
            chrome,
            pixmap,
            bgra,
            ..
        } = &mut *r;
        if !PopupRenderer::ensure_pixmap(pixmap, width, height) {
            out.clear();
            return;
        }
        let Some(px_buf) = pixmap.as_mut() else {
            out.clear();
            return;
        };
        let mut pm = px_buf.as_mut();
        draw_popover_glass_frame(&mut pm, full, radius, theme, pop_bg, pop_border);
        chrome.draw_text_line(
            &mut pm,
            &display,
            tx,
            10.5 * dpi,
            theme.fg,
            true,
            false,
            TextAlign::Left,
            tx,
        );
        PopupRenderer::copy_pixmap_to_bgra(px_buf, bgra, byte_len, out);
    });
}

/// Renders the non-activating tab hover preview card into an opaque top-down BGRA buffer.
pub fn render_hover_preview_card(
    data: &HoverPreviewData,
    theme: &ThemeTokens,
    dpi_scale: f32,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let mut out = Vec::new();
    render_hover_preview_card_into(data, theme, dpi_scale, width, height, &mut out);
    out
}

pub(super) fn render_hover_preview_card_into(
    data: &HoverPreviewData,
    theme: &ThemeTokens,
    dpi_scale: f32,
    width: u32,
    height: u32,
    out: &mut Vec<u8>,
) {
    if width == 0 || height == 0 {
        out.clear();
        return;
    }
    let Some(byte_len) = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
    else {
        out.clear();
        return;
    };

    let dpi = safe_dpi(dpi_scale);
    let fallback = if theme.is_dark {
        Color::hex(0x000000)
    } else {
        Color::hex(0xFFFFFF)
    };
    let base_bg = theme.bg.opaque_over(fallback);
    let pop_bg = theme.pop_bg.opaque_over(base_bg);
    let pop_border = theme.pop_border.opaque_over(pop_bg);
    let input_bg = theme.input_bg.opaque_over(pop_bg);
    let accent_soft = theme.accent_soft.opaque_over(pop_bg);
    let accent_border = theme.accent_border.opaque_over(pop_bg);

    let full = Rect::new(0, 0, width as i32, height as i32);
    let pad = scale_px(8, dpi);
    let thumb_h = (height as i32 - scale_px(56, dpi)).max(24);
    let thumb_rect = Rect::new(pad, pad, (width as i32 - 2 * pad).max(1), thumb_h);

    POPUP_RENDERER.with(|cell| {
        let Ok(mut r) = cell.try_borrow_mut() else {
            return;
        };
        let PopupRenderer {
            chrome,
            pixmap,
            bgra,
            preview_cache,
            ..
        } = &mut *r;
        if !PopupRenderer::ensure_pixmap(pixmap, width, height) {
            out.clear();
            return;
        }
        let Some(px_buf) = pixmap.as_mut() else {
            out.clear();
            return;
        };
        let mut pm = px_buf.as_mut();
        draw_popover_glass_frame(&mut pm, full, 10.0 * dpi, theme, pop_bg, pop_border);

        let thumb_ref = data.preview_path.as_deref().and_then(|path| {
            load_preview_pixmap_cached(
                preview_cache,
                path,
                thumb_rect.w as u32,
                thumb_rect.h as u32,
            )
        });

        if let Some(img_pm) = thumb_ref {
            draw_rounded_pixmap(&mut pm, img_pm, thumb_rect, 6.0 * dpi);
            if data.is_sleeping {
                let veil = Color::rgba(pop_bg.r, pop_bg.g, pop_bg.b, 0x7A);
                draw_rounded_rect(&mut pm, thumb_rect, 6.0 * dpi, Some(veil), None);
            }
            draw_rounded_rect(
                &mut pm,
                thumb_rect,
                6.0 * dpi,
                None,
                Some((pop_border, 1.0)),
            );
        } else {
            draw_rounded_rect(
                &mut pm,
                thumb_rect,
                6.0 * dpi,
                Some(input_bg),
                Some((pop_border, 1.0)),
            );
            let icon_sz = scale_px(26, dpi).max(12) as u32;
            let icon_id = if data.is_sleeping {
                IconId::Sleep
            } else {
                IconId::Globe
            };
            let ix = thumb_rect.x + (thumb_rect.w - icon_sz as i32) / 2;
            let iy = thumb_rect.y + (thumb_rect.h - icon_sz as i32) / 2;
            chrome.draw_icon(
                &mut pm,
                icon_id,
                icon_sz,
                theme.muted_fg,
                ix,
                iy,
                thumb_rect,
                0.85,
            );
        }

        // Info rows below thumbnail.
        let title_y = thumb_rect.bottom() + scale_px(6, dpi);
        let title_rect = Rect::new(pad, title_y, thumb_rect.w, scale_px(19, dpi));
        let title_text = if data.title.trim().is_empty() {
            "Yeni Sekme"
        } else {
            data.title.as_str()
        };
        chrome.draw_text_line(
            &mut pm,
            title_text,
            title_rect,
            11.5 * dpi,
            theme.fg,
            false,
            true,
            TextAlign::Left,
            title_rect,
        );

        let meta_y = title_rect.bottom() + scale_px(2, dpi);
        let meta_h = scale_px(18, dpi);
        let pill_w = ((data.status_label.chars().count() as f32 * 6.0 + 14.0) * dpi)
            .round()
            .clamp(48.0 * dpi, (thumb_rect.w as f32 * 0.56).max(48.0 * dpi)) as i32;
        let pill_rect = Rect::new(
            thumb_rect.right() - pill_w,
            meta_y,
            pill_w,
            meta_h,
        );
        let (pill_bg, pill_border, pill_fg) = if data.is_sleeping {
            (input_bg, pop_border, theme.muted_fg)
        } else {
            (accent_soft, accent_border, theme.fg)
        };
        draw_rounded_rect(
            &mut pm,
            pill_rect,
            meta_h as f32 * 0.5,
            Some(pill_bg),
            Some((pill_border, 1.0)),
        );
        chrome.draw_text_line(
            &mut pm,
            &data.status_label,
            pill_rect,
            8.8 * dpi,
            pill_fg,
            true,
            true,
            TextAlign::Center,
            pill_rect,
        );

        let dom_w = (pill_rect.x - pad - scale_px(6, dpi)).max(10);
        let dom_rect = Rect::new(pad, meta_y, dom_w, meta_h);
        let dom_text = if data.domain.is_empty() {
            "about:blank"
        } else {
            data.domain.as_str()
        };
        chrome.draw_text_line(
            &mut pm,
            dom_text,
            dom_rect,
            10.0 * dpi,
            theme.muted_fg,
            true,
            false,
            TextAlign::Left,
            dom_rect,
        );

        PopupRenderer::copy_pixmap_to_bgra(px_buf, bgra, byte_len, out);
    });
}

/// Renders an interactive popover surface into an opaque top-down BGRA buffer (scrolled + keyboard selection).
#[allow(clippy::too_many_arguments)]
pub fn render_popover_bgra_scrolled_sel(
    kind: &PopupKind,
    data: &PopoverData,
    theme: &ThemeTokens,
    dpi_scale: f32,
    width: u32,
    height: u32,
    hovered_idx: Option<usize>,
    selected_idx: Option<usize>,
    scroll_offset: i32,
) -> Vec<u8> {
    let mut out = Vec::new();
    render_popover_bgra_scrolled_sel_into(
        kind,
        data,
        theme,
        dpi_scale,
        width,
        height,
        hovered_idx,
        selected_idx,
        scroll_offset,
        &mut out,
    );
    out
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_popover_bgra_scrolled_sel_into(
    kind: &PopupKind,
    data: &PopoverData,
    theme: &ThemeTokens,
    dpi_scale: f32,
    width: u32,
    height: u32,
    hovered_idx: Option<usize>,
    selected_idx: Option<usize>,
    scroll_offset: i32,
    out: &mut Vec<u8>,
) {
    if width == 0 || height == 0 {
        out.clear();
        return;
    }
    let Some(byte_len) = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
    else {
        out.clear();
        return;
    };

    let dpi = safe_dpi(dpi_scale);
    let fallback = if theme.is_dark {
        Color::hex(0x000000)
    } else {
        Color::hex(0xFFFFFF)
    };
    let base_bg = theme.bg.opaque_over(fallback);
    let pop_bg = theme.pop_bg.opaque_over(base_bg);
    let pop_border = theme.pop_border.opaque_over(pop_bg);
    let input_bg = theme.input_bg.opaque_over(pop_bg);
    let hover_bg = theme.hover.opaque_over(pop_bg);
    let accent_soft = theme.accent_soft.opaque_over(pop_bg);
    let accent_border = theme.accent_border.opaque_over(pop_bg);
    let danger_red = theme.danger_fg();

    let full = Rect::new(0, 0, width as i32, height as i32);
    let radius = if theme.is_swiss() {
        (theme.ctrl_radius * dpi).clamp(2.0 * dpi, 6.0 * dpi)
    } else if matches!(kind, PopupKind::SettingsDrawer(_)) {
        12.0 * dpi
    } else {
        9.0 * dpi
    };

    let (regions, max_scroll, content_clip) = build_popover_regions_with_scroll(
        kind,
        data,
        width as i32,
        height as i32,
        dpi,
        scroll_offset,
    );
    let clamped_scroll = scroll_offset.clamp(0, max_scroll);
    let ctrl_r = (theme.ctrl_radius * dpi).min(8.0 * dpi);
    let needs_scratch = content_clip.is_some_and(|c| !c.is_empty());
    let preview_src = match kind {
        PopupKind::ScreenshotPreview(model) => Some((
            model.preview_w,
            model.preview_h,
            model.preview_rgba.as_ref(),
        )),
        _ => None,
    };

    POPUP_RENDERER.with(|cell| {
        let Ok(mut r) = cell.try_borrow_mut() else {
            return;
        };
        let PopupRenderer {
            chrome,
            pixmap,
            clip_scratch,
            bgra,
            preview_cache,
        } = &mut *r;
        if !PopupRenderer::ensure_pixmap(pixmap, width, height) {
            out.clear();
            return;
        }
        if needs_scratch {
            let _ = PopupRenderer::ensure_pixmap(clip_scratch, width, height);
        }
        let Some(px_buf) = pixmap.as_mut() else {
            out.clear();
            return;
        };
        let mut pm = px_buf.as_mut();
        draw_popover_glass_frame(&mut pm, full, radius, theme, pop_bg, pop_border);

        for (idx, reg) in regions.iter().enumerate() {
            let hovered = hovered_idx == Some(idx) && reg.action.is_some();
            let selected = selected_idx == Some(idx) && reg.action.is_some();
            let rect = reg.rect;
            let eff_clip = reg.clip.unwrap_or(full);
            let visible_box = intersect_rect(rect, eff_clip);
            if visible_box.is_empty() {
                continue;
            }
            let needs_offscreen_clip = reg.clip.is_some()
                && (rect.x < eff_clip.x
                    || rect.y < eff_clip.y
                    || rect.right() > eff_clip.right()
                    || rect.bottom() > eff_clip.bottom());

            if needs_offscreen_clip {
                if let Some(ref mut scratch) = clip_scratch {
                    let pw_px = width as usize;
                    let row_bytes = visible_box.w as usize * 4;
                    {
                        let src_data = pm.data_mut();
                        let dst_data = scratch.data_mut();
                        for py in visible_box.y..visible_box.bottom() {
                            let off = (py as usize * pw_px + visible_box.x as usize) * 4;
                            dst_data[off..off + row_bytes]
                                .copy_from_slice(&src_data[off..off + row_bytes]);
                        }
                    }
                    let mut spm = scratch.as_mut();
                    draw_single_region(
                        &mut spm,
                        chrome,
                        preview_cache,
                        &reg.kind,
                        preview_src,
                        rect,
                        eff_clip,
                        hovered,
                        selected,
                        dpi,
                        ctrl_r,
                        theme,
                        pop_bg,
                        pop_border,
                        input_bg,
                        hover_bg,
                        accent_soft,
                        accent_border,
                        danger_red,
                    );
                    let src_data = scratch.data();
                    let dst_data = pm.data_mut();
                    for py in visible_box.y..visible_box.bottom() {
                        let off = (py as usize * pw_px + visible_box.x as usize) * 4;
                        dst_data[off..off + row_bytes]
                            .copy_from_slice(&src_data[off..off + row_bytes]);
                    }
                    continue;
                }
            }

            draw_single_region(
                &mut pm,
                chrome,
                preview_cache,
                &reg.kind,
                preview_src,
                rect,
                eff_clip,
                hovered,
                selected,
                dpi,
                ctrl_r,
                theme,
                pop_bg,
                pop_border,
                input_bg,
                hover_bg,
                accent_soft,
                accent_border,
                danger_red,
            );
        }

        if max_scroll > 0 {
            if let Some(clip) = content_clip {
                let track_w = scale_px(4, dpi).max(3);
                let track_pad = scale_px(6, dpi);
                let track_y = clip.y + track_pad;
                let track_h = (clip.h - 2 * track_pad).max(20);
                let track_x = clip.right() - scale_px(8, dpi);
                let total_h = clip.h + max_scroll;
                let max_thumb_h = (track_h as f32).max(1.0);
                let min_thumb_h = (scale_px(28, dpi) as f32).min(max_thumb_h);
                let thumb_h = ((clip.h as f32 / total_h.max(1) as f32) * track_h as f32)
                    .round()
                    .clamp(min_thumb_h, max_thumb_h) as i32;
                let travel = (track_h - thumb_h).max(0);
                let thumb_y = track_y
                    + ((clamped_scroll as f32 / max_scroll as f32) * travel as f32).round() as i32;
                let thumb_color = if theme.is_dark {
                    Color::rgba(255, 255, 255, 0x3D)
                } else {
                    Color::rgba(15, 23, 42, 0x38)
                };
                draw_rounded_rect(
                    &mut pm,
                    Rect::new(track_x, thumb_y, track_w, thumb_h),
                    track_w as f32 * 0.5,
                    Some(thumb_color),
                    None,
                );
            }
        }

        draw_rounded_rect(&mut pm, full, radius, None, Some((pop_border, 1.0)));
        PopupRenderer::copy_pixmap_to_bgra(px_buf, bgra, byte_len, out);
    });
}

/// Renders an interactive popover surface into an opaque top-down BGRA buffer (scrolled).
#[allow(clippy::too_many_arguments)]
pub fn render_popover_bgra_scrolled(
    kind: &PopupKind,
    data: &PopoverData,
    theme: &ThemeTokens,
    dpi_scale: f32,
    width: u32,
    height: u32,
    hovered_idx: Option<usize>,
    scroll_offset: i32,
) -> Vec<u8> {
    render_popover_bgra_scrolled_sel(
        kind,
        data,
        theme,
        dpi_scale,
        width,
        height,
        hovered_idx,
        None,
        scroll_offset,
    )
}

/// Renders an interactive popover surface into an opaque top-down BGRA buffer.
pub fn render_popover_bgra(
    kind: &PopupKind,
    data: &PopoverData,
    theme: &ThemeTokens,
    dpi_scale: f32,
    width: u32,
    height: u32,
    hovered_idx: Option<usize>,
) -> Vec<u8> {
    render_popover_bgra_scrolled(kind, data, theme, dpi_scale, width, height, hovered_idx, 0)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_single_region(
    pm: &mut tiny_skia::PixmapMut<'_>,
    renderer: &mut ChromeRenderer,
    preview_cache: &[(PreviewCacheKey, tiny_skia::Pixmap)],
    kind: &RegionKind,
    preview_src: Option<(u32, u32, &[u8])>,
    r: Rect,
    eff_clip: Rect,
    hovered: bool,
    selected: bool,
    dpi: f32,
    ctrl_r: f32,
    theme: &ThemeTokens,
    pop_bg: Color,
    pop_border: Color,
    input_bg: Color,
    hover_bg: Color,
    accent_soft: Color,
    accent_border: Color,
    danger_red: Color,
) {
    if selected {
        let sel_r = match kind {
            RegionKind::MenuRow { .. }
            | RegionKind::ListRow { .. }
            | RegionKind::AutocompleteRow { .. }
            | RegionKind::WorkspaceMoveRow { .. }
            | RegionKind::IconButton { .. } => 6.0 * dpi,
            RegionKind::TogglePill { .. } | RegionKind::Chip { .. } => r.h as f32 * 0.5,
            _ => ctrl_r,
        };
        draw_rounded_rect(pm, r, sel_r, Some(accent_soft), Some((accent_border, 1.0)));
    }
    match kind {
        RegionKind::Divider => {
            fill_rect(pm, intersect_rect(r, eff_clip), pop_border);
        }
        RegionKind::CardBg => {
            draw_rounded_rect(pm, r, ctrl_r, Some(input_bg), Some((pop_border, 1.0)));
        }
        RegionKind::TabSwitcherCard {
            title,
            domain,
            is_sleeping,
            playing_audio,
            muted,
            preview_path,
            is_selected,
        } => {
            let bg = if *is_selected {
                accent_soft
            } else if hovered {
                hover_bg
            } else {
                input_bg
            };
            let border = if *is_selected {
                (theme.accent, (2.0 * dpi).max(2.0))
            } else if hovered {
                (accent_border, 1.0)
            } else {
                (pop_border, 1.0)
            };
            let card_r = (ctrl_r + 2.0 * dpi).min(10.0 * dpi);
            draw_rounded_rect(pm, r, card_r, Some(bg), Some(border));

            let pad = scale_px(6, dpi);
            let thumb_h = (r.h - scale_px(44, dpi)).max(24);
            let thumb_r = Rect::new(r.x + pad, r.y + pad, (r.w - 2 * pad).max(1), thumb_h);
            let inner_r = (card_r - 2.0 * dpi).max(3.0 * dpi);
            // Cache-only preview lookup: NEVER blocks UI thread on disk reads or decoding.
            let cached_pm = preview_path.as_deref().and_then(|p| {
                preview_cache
                    .iter()
                    .rev()
                    .find(|((kp, _, _, _, _), _)| kp == p)
                    .map(|(_, pm)| pm)
            });
            if let Some(src_pm) = cached_pm {
                draw_rounded_pixmap(pm, src_pm, thumb_r, inner_r);
                if *is_sleeping {
                    let veil = Color::rgba(pop_bg.r, pop_bg.g, pop_bg.b, 0x70);
                    draw_rounded_rect(pm, thumb_r, inner_r, Some(veil), None);
                }
                draw_rounded_rect(pm, thumb_r, inner_r, None, Some((pop_border, 1.0)));
            } else {
                draw_rounded_rect(pm, thumb_r, inner_r, Some(pop_bg), Some((pop_border, 1.0)));
                let ico_sz = scale_px(20, dpi).max(12) as u32;
                let ico_id = if *muted {
                    IconId::Mute
                } else if *playing_audio {
                    IconId::Audio
                } else if *is_sleeping {
                    IconId::Sleep
                } else {
                    IconId::Globe
                };
                let ix = thumb_r.x + (thumb_r.w - ico_sz as i32) / 2;
                let iy = thumb_r.y + (thumb_r.h - ico_sz as i32) / 2;
                let tint = if *playing_audio && !*muted {
                    theme.accent
                } else {
                    theme.muted_fg
                };
                renderer.draw_icon(pm, ico_id, ico_sz, tint, ix, iy, thumb_r, 0.9);
            }

            // Optional compact audio/sleep badge in top-right corner of preview area.
            if *playing_audio || *muted || *is_sleeping {
                let badge_sz = scale_px(16, dpi).max(12);
                let bx = thumb_r.right() - badge_sz - scale_px(3, dpi);
                let by = thumb_r.y + scale_px(3, dpi);
                let br = Rect::new(bx, by, badge_sz, badge_sz);
                draw_rounded_rect(
                    pm,
                    br,
                    badge_sz as f32 * 0.5,
                    Some(pop_bg),
                    Some((pop_border, 1.0)),
                );
                let bi_sz = scale_px(10, dpi).max(8) as u32;
                let (bi_id, bi_tint) = if *muted {
                    (IconId::Mute, danger_red)
                } else if *playing_audio {
                    (IconId::Audio, theme.accent)
                } else {
                    (IconId::Sleep, theme.muted_fg)
                };
                renderer.draw_icon(
                    pm,
                    bi_id,
                    bi_sz,
                    bi_tint,
                    bx + (badge_sz - bi_sz as i32) / 2,
                    by + (badge_sz - bi_sz as i32) / 2,
                    thumb_r,
                    1.0,
                );
            }

            let title_y = thumb_r.bottom() + scale_px(4, dpi);
            let title_r = Rect::new(r.x + pad, title_y, (r.w - 2 * pad).max(1), scale_px(16, dpi));
            let title_txt = if title.trim().is_empty() {
                "Yeni Sekme"
            } else {
                title.as_str()
            };
            renderer.draw_text_line(
                pm,
                title_txt,
                title_r,
                10.5 * dpi,
                theme.fg,
                false,
                true,
                TextAlign::Left,
                intersect_rect(title_r, eff_clip),
            );
            let dom_r = Rect::new(
                r.x + pad,
                title_r.bottom(),
                (r.w - 2 * pad).max(1),
                scale_px(14, dpi),
            );
            let dom_txt = if domain.is_empty() {
                "anvil://home"
            } else {
                domain.as_str()
            };
            renderer.draw_text_line(
                pm,
                dom_txt,
                dom_r,
                9.0 * dpi,
                theme.muted_fg,
                true,
                false,
                TextAlign::Left,
                intersect_rect(dom_r, eff_clip),
            );
        }
        RegionKind::TabGroupColorSwatch { color, selected: is_sel } => {
            let (dot_col, _, _, _) = crate::ui::renderer::tab_group_palette(*color, theme);
            let rad = r.h as f32 * 0.5;
            if *is_sel || hovered {
                let ring = Rect::new(r.x - 1, r.y - 1, r.w + 2, r.h + 2);
                draw_rounded_rect(
                    pm,
                    ring,
                    ring.h as f32 * 0.5,
                    None,
                    Some((if *is_sel { theme.fg } else { accent_border }, (1.6 * dpi).max(1.5))),
                );
            }
            let inset = scale_px(2, dpi);
            let dot_r = Rect::new(
                r.x + inset,
                r.y + inset,
                (r.w - 2 * inset).max(4),
                (r.h - 2 * inset).max(4),
            );
            draw_rounded_rect(pm, dot_r, (rad - inset as f32).max(2.0), Some(dot_col), None);
        }
        RegionKind::DownloadProgressBar { percent, paused } => {
            let track_r = (r.h as f32 * 0.5).max(1.5);
            let track_bg = Color::rgba(pop_border.r, pop_border.g, pop_border.b, 0x99)
                .opaque_over(input_bg);
            draw_rounded_rect(pm, r, track_r, Some(track_bg), None);
            let fill_color = if *paused {
                theme.muted_fg
            } else {
                theme.accent
            };
            let max_w = (r.w as f32).max(0.0);
            let fill_w = if max_w < 1.0 {
                0
            } else {
                match *percent {
                    Some(pct) => {
                        let min_w = if pct > 0 { 2.0_f32.min(max_w) } else { 0.0 };
                        ((r.w as f32) * (pct.min(100) as f32 / 100.0))
                            .round()
                            .clamp(min_w, max_w) as i32
                    }
                    None => {
                        let min_w = 4.0_f32.min(max_w);
                        ((r.w as f32) * 0.35).round().clamp(min_w, max_w) as i32
                    }
                }
            };
            if fill_w > 0 {
                draw_rounded_rect(
                    pm,
                    Rect::new(r.x, r.y, fill_w, r.h),
                    track_r,
                    Some(fill_color),
                    None,
                );
            }
        }
        RegionKind::StaticLabel {
            text,
            font_logical,
            bold,
            mono,
            muted,
            align,
        } => {
            let fg = if *muted { theme.muted_fg } else { theme.fg };
            renderer.draw_text_line(
                pm,
                text,
                r,
                *font_logical as f32 * dpi,
                fg,
                *mono,
                *bold,
                *align,
                eff_clip,
            );
        }
        RegionKind::InfoBox { text, mono } => {
            draw_rounded_rect(pm, r, ctrl_r, Some(input_bg), Some((pop_border, 1.0)));
            let tx = Rect::new(
                r.x + scale_px(10, dpi),
                r.y,
                (r.w - scale_px(20, dpi)).max(1),
                r.h,
            );
            renderer.draw_text_line(
                pm,
                text,
                tx,
                10.5 * dpi,
                theme.fg,
                *mono,
                false,
                TextAlign::Left,
                intersect_rect(tx, eff_clip),
            );
        }
        RegionKind::CategoryRow { icon, label, active } => {
            let (bg, border, fg, tint) = if *active {
                (accent_soft, Some((accent_border, 1.0)), theme.fg, theme.accent)
            } else if hovered {
                (hover_bg, None, theme.fg, theme.fg)
            } else {
                (Color::rgba(0, 0, 0, 0), None, theme.muted_fg, theme.muted_fg)
            };
            if bg.a > 0 || border.is_some() {
                draw_rounded_rect(pm, r, ctrl_r, (bg.a > 0).then_some(bg), border);
            }
            let icon_sz = scale_px(14, dpi).max(10) as u32;
            let ix = r.x + scale_px(10, dpi);
            let iy = r.y + (r.h - icon_sz as i32) / 2;
            renderer.draw_icon(pm, *icon, icon_sz, tint, ix, iy, eff_clip, 1.0);
            let tx = Rect::new(
                ix + icon_sz as i32 + scale_px(9, dpi),
                r.y,
                (r.right() - scale_px(8, dpi) - (ix + icon_sz as i32 + scale_px(9, dpi))).max(1),
                r.h,
            );
            renderer.draw_text_line(pm, label, tx, 11.2 * dpi, fg, false, *active, TextAlign::Left, intersect_rect(tx, eff_clip));
        }
        RegionKind::ToggleRow { label, on } => {
            let bg = if hovered { hover_bg } else { input_bg };
            let border = if hovered { accent_border } else { pop_border };
            draw_rounded_rect(pm, r, ctrl_r, Some(bg), Some((border, 1.0)));
            let tw = scale_px(44, dpi);
            let th = scale_px(22, dpi);
            let tr = Rect::new(r.right() - scale_px(10, dpi) - tw, r.y + (r.h - th) / 2, tw, th);
            let tx = Rect::new(
                r.x + scale_px(12, dpi),
                r.y,
                (tr.x - r.x - scale_px(20, dpi)).max(1),
                r.h,
            );
            renderer.draw_text_line(pm, label, tx, 11.0 * dpi, theme.fg, false, false, TextAlign::Left, intersect_rect(tx, eff_clip));
            let pill_bg = if *on { theme.accent } else { Color::rgba(theme.muted_fg.r, theme.muted_fg.g, theme.muted_fg.b, 0x33) };
            let pill_border = if *on { theme.accent } else { pop_border };
            draw_rounded_rect(pm, tr, th as f32 * 0.5, Some(pill_bg), Some((pill_border, 1.0)));
            let knob_d = (th - scale_px(6, dpi)).max(8);
            let knob_x = if *on {
                tr.right() - scale_px(3, dpi) - knob_d
            } else {
                tr.x + scale_px(3, dpi)
            };
            let knob_r = Rect::new(knob_x, tr.y + (th - knob_d) / 2, knob_d, knob_d);
            let knob_color = if *on { theme.accent_fg() } else { theme.muted_fg };
            draw_rounded_rect(pm, knob_r, knob_d as f32 * 0.5, Some(knob_color), None);
        }
        RegionKind::PasswordCard { site_name, username } => {
            draw_rounded_rect(pm, r, ctrl_r, Some(input_bg), Some((pop_border, 1.0)));
            let tx_x = r.x + scale_px(10, dpi);
            let tx_w = (r.w - scale_px(20, dpi)).max(1);
            let top_r = Rect::new(tx_x, r.y + scale_px(6, dpi), tx_w, scale_px(17, dpi));
            let sub_r = Rect::new(tx_x, top_r.bottom() + scale_px(1, dpi), tx_w, scale_px(15, dpi));
            renderer.draw_text_line(pm, site_name, top_r, 11.2 * dpi, theme.fg, false, true, TextAlign::Left, intersect_rect(top_r, eff_clip));
            renderer.draw_text_line(pm, username, sub_r, 9.8 * dpi, theme.muted_fg, true, false, TextAlign::Left, intersect_rect(sub_r, eff_clip));
        }
        RegionKind::PasswordRow { site_name, username } => {
            draw_rounded_rect(pm, r, ctrl_r, Some(input_bg), Some((pop_border, 1.0)));
            let icon_sz = scale_px(14, dpi).max(10) as u32;
            let ix = r.x + scale_px(10, dpi);
            let iy = r.y + (r.h - icon_sz as i32) / 2;
            renderer.draw_icon(pm, IconId::Key, icon_sz, theme.accent, ix, iy, eff_clip, 1.0);
            let tx_x = ix + icon_sz as i32 + scale_px(10, dpi);
            let tx_w = (r.right() - scale_px(10, dpi) - tx_x).max(1);
            let top_r = Rect::new(tx_x, r.y + scale_px(6, dpi), tx_w, scale_px(17, dpi));
            let sub_r = Rect::new(tx_x, top_r.bottom() + scale_px(1, dpi), tx_w, scale_px(15, dpi));
            renderer.draw_text_line(pm, site_name, top_r, 10.8 * dpi, theme.fg, false, true, TextAlign::Left, intersect_rect(top_r, eff_clip));
            renderer.draw_text_line(pm, username, sub_r, 9.5 * dpi, theme.muted_fg, true, false, TextAlign::Left, intersect_rect(sub_r, eff_clip));
        }
        RegionKind::StatBox { label, value } => {
            draw_rounded_rect(pm, r, ctrl_r, Some(input_bg), Some((pop_border, 1.0)));
            let val_r = Rect::new(r.x + scale_px(6, dpi), r.y + scale_px(5, dpi), r.w - scale_px(12, dpi), scale_px(22, dpi));
            let lbl_r = Rect::new(r.x + scale_px(6, dpi), val_r.bottom(), r.w - scale_px(12, dpi), scale_px(16, dpi));
            renderer.draw_text_line(pm, value, val_r, 15.0 * dpi, theme.fg, true, true, TextAlign::Center, intersect_rect(val_r, eff_clip));
            renderer.draw_text_line(pm, label, lbl_r, 9.5 * dpi, theme.muted_fg, false, false, TextAlign::Center, intersect_rect(lbl_r, eff_clip));
        }
        RegionKind::TogglePill { on } => {
            let pill_bg = if *on { theme.accent } else { input_bg };
            let border = if *on { theme.accent } else { pop_border };
            draw_rounded_rect(pm, r, r.h as f32 * 0.5, Some(pill_bg), Some((border, 1.0)));
            let knob_d = (r.h - scale_px(6, dpi)).max(8);
            let knob_x = if *on {
                r.right() - scale_px(3, dpi) - knob_d
            } else {
                r.x + scale_px(3, dpi)
            };
            let knob_r = Rect::new(knob_x, r.y + (r.h - knob_d) / 2, knob_d, knob_d);
            let knob_color = if *on { theme.accent_fg() } else { theme.muted_fg };
            draw_rounded_rect(pm, knob_r, knob_d as f32 * 0.5, Some(knob_color), None);
        }
        RegionKind::PillButton {
            label,
            active,
            primary,
            disabled,
        } => {
            let (bg, border, fg) = if *disabled {
                let dim_bg = Color::rgba(input_bg.r, input_bg.g, input_bg.b, 0x99).opaque_over(pop_bg);
                let dim_border =
                    Color::rgba(pop_border.r, pop_border.g, pop_border.b, 0x7A).opaque_over(dim_bg);
                let dim_fg = Color::rgba(theme.muted_fg.r, theme.muted_fg.g, theme.muted_fg.b, 0x80)
                    .opaque_over(dim_bg);
                (dim_bg, dim_border, dim_fg)
            } else if *active {
                (
                    if hovered { accent_border } else { accent_soft },
                    accent_border,
                    theme.fg,
                )
            } else if *primary {
                (
                    if hovered { hover_bg } else { accent_soft },
                    accent_border,
                    theme.fg,
                )
            } else {
                (
                    if hovered { hover_bg } else { input_bg },
                    if hovered { accent_border } else { pop_border },
                    theme.fg,
                )
            };
            draw_rounded_rect(pm, r, ctrl_r, Some(bg), Some((border, 1.0)));
            let tx = Rect::new(r.x + scale_px(4, dpi), r.y, (r.w - scale_px(8, dpi)).max(1), r.h);
            renderer.draw_text_line(
                pm,
                label,
                tx,
                10.5 * dpi,
                fg,
                false,
                *active || *primary,
                TextAlign::Center,
                intersect_rect(tx, eff_clip),
            );
        }
        RegionKind::PrimaryPill { label } => {
            let (border, border_w) = if hovered {
                (theme.fg, 1.5)
            } else {
                (theme.accent, 1.0)
            };
            draw_rounded_rect(pm, r, ctrl_r, Some(theme.accent), Some((border, border_w)));
            let tx = Rect::new(r.x + scale_px(4, dpi), r.y, (r.w - scale_px(8, dpi)).max(1), r.h);
            renderer.draw_text_line(
                pm,
                label,
                tx,
                10.5 * dpi,
                theme.accent_fg(),
                false,
                true,
                TextAlign::Center,
                intersect_rect(tx, eff_clip),
            );
        }
        RegionKind::ImagePreview => {
            let frame_r = if theme.is_swiss() {
                4.0 * dpi
            } else {
                10.0 * dpi
            };
            let border_col = if hovered {
                accent_border
            } else {
                theme.border.opaque_over(pop_bg)
            };
            draw_rounded_rect(pm, r, frame_r, Some(input_bg), None);
            let drawn = preview_src.is_some_and(|(pw, ph, rgba)| {
                draw_image_preview_letterboxed(pm, pw, ph, rgba, r, frame_r)
            });
            if !drawn {
                let icon_sz = scale_px(28, dpi).max(16) as u32;
                let ix = r.x + (r.w - icon_sz as i32) / 2;
                let iy = r.y + (r.h - icon_sz as i32) / 2;
                renderer.draw_icon(
                    pm,
                    IconId::Camera,
                    icon_sz,
                    theme.muted_fg,
                    ix,
                    iy,
                    eff_clip,
                    0.85,
                );
            }
            draw_rounded_rect(pm, r, frame_r, None, Some((border_col, 1.0)));
        }
        RegionKind::Chip { label, removable } => {
            let bg = if hovered { hover_bg } else { input_bg };
            let border = if hovered { accent_border } else { pop_border };
            draw_rounded_rect(pm, r, r.h as f32 * 0.5, Some(bg), Some((border, 1.0)));
            if *removable {
                let icon_sz = scale_px(10, dpi).max(8) as u32;
                let ix = r.right() - scale_px(7, dpi) - icon_sz as i32;
                let iy = r.y + (r.h - icon_sz as i32) / 2;
                let tx_r = Rect::new(
                    r.x + scale_px(8, dpi),
                    r.y,
                    (ix - r.x - scale_px(11, dpi)).max(10),
                    r.h,
                );
                renderer.draw_text_line(pm, label, tx_r, 9.8 * dpi, theme.fg, true, false, TextAlign::Left, intersect_rect(tx_r, eff_clip));
                renderer.draw_icon(pm, IconId::Close, icon_sz, theme.muted_fg, ix, iy, eff_clip, 1.0);
            } else {
                renderer.draw_text_line(pm, label, r, 10.0 * dpi, theme.fg, true, true, TextAlign::Center, eff_clip);
            }
        }
        RegionKind::ThemeTile {
            theme_id,
            label,
            selected,
        } => {
            let tok = crate::theme::theme_by_id(*theme_id);
            let tile_bg = if *selected {
                accent_soft
            } else if hovered {
                hover_bg
            } else {
                input_bg
            };
            let border = if *selected {
                (theme.accent, 1.8 * dpi)
            } else if hovered {
                (accent_border, 1.0)
            } else {
                (pop_border, 1.0)
            };
            draw_rounded_rect(pm, r, ctrl_r, Some(tile_bg), Some(border));

            // Mini-browser preview swatch rendered with this theme's real tokens.
            let pad_x = scale_px(8, dpi);
            let pv_w = scale_px(48, dpi);
            let pv_h = scale_px(32, dpi).min((r.h - scale_px(12, dpi)).max(16));
            let pv_x = r.x + pad_x;
            let pv_y = r.y + (r.h - pv_h) / 2;
            let pv = Rect::new(pv_x, pv_y, pv_w, pv_h);
            let sw_fb = if tok.is_dark {
                Color::hex(0x000000)
            } else {
                Color::hex(0xFFFFFF)
            };
            let t_bg = tok.bg.opaque_over(sw_fb);
            let t_surf = tok.surface.opaque_over(t_bg);
            let t_border = tok.border.opaque_over(t_bg);
            let t_input = tok.input_bg.opaque_over(t_surf);
            let t_muted = tok.muted_fg.opaque_over(t_bg);
            let t_muted_soft =
                Color::rgba(t_muted.r, t_muted.g, t_muted.b, 0x55).opaque_over(t_bg);

            let sw_r = if tok.is_swiss() { 2.0 * dpi } else { 5.0 * dpi };
            draw_rounded_rect(pm, pv, sw_r, Some(t_bg), Some((t_border, 1.0)));

            // Mini left rail + top bar strip.
            let bar_h = scale_px(9, dpi).max(6).min(pv.h - 4);
            let rail_w = scale_px(12, dpi).max(8).min(pv.w / 3);
            let bar_r = Rect::new(pv.x + 1, pv.y + 1, (pv.w - 2).max(1), bar_h);
            fill_rect(pm, bar_r, t_surf);
            fill_rect(pm, Rect::new(pv.x + 1, bar_r.bottom(), (pv.w - 2).max(1), 1), t_border);

            let rail_r = Rect::new(
                pv.x + 1,
                bar_r.bottom() + 1,
                rail_w,
                (pv.bottom() - 1 - (bar_r.bottom() + 1)).max(1),
            );
            fill_rect(pm, rail_r, if tok.is_swiss() { t_bg } else { t_surf });
            fill_rect(pm, Rect::new(rail_r.right(), rail_r.y, 1, rail_r.h), t_border);

            // Mini URL pill + accent pill dot inside top bar.
            let url_h = scale_px(4, dpi).max(3);
            let url_w = (pv.w - scale_px(16, dpi)).max(10);
            let url_r = Rect::new(
                pv.x + scale_px(4, dpi),
                bar_r.y + (bar_r.h - url_h) / 2,
                url_w,
                url_h,
            );
            let url_sw_r = if tok.is_swiss() { 1.0 } else { url_h as f32 * 0.5 };
            draw_rounded_rect(pm, url_r, url_sw_r, Some(t_input), Some((t_border, 0.5)));
            let dot_sz = scale_px(5, dpi).max(4);
            let dot_r = Rect::new(
                pv.right() - scale_px(4, dpi) - dot_sz,
                bar_r.y + (bar_r.h - dot_sz) / 2,
                dot_sz,
                dot_sz,
            );
            draw_rounded_rect(pm, dot_r, dot_sz as f32 * 0.5, Some(tok.accent), None);

            // Mini active tab indicator on left rail.
            let ind_h = scale_px(7, dpi).max(4).min(rail_r.h.max(4));
            draw_rounded_rect(
                pm,
                Rect::new(rail_r.x + 2, rail_r.y + scale_px(4, dpi), 2, ind_h),
                if tok.is_swiss() { 0.0 } else { 1.0 },
                Some(tok.accent),
                None,
            );
            draw_rounded_rect(
                pm,
                Rect::new(rail_r.x + 5, rail_r.y + scale_px(5, dpi), (rail_r.w - 7).max(2), scale_px(4, dpi).max(3)),
                if tok.is_swiss() { 0.0 } else { 1.5 },
                Some(tok.accent_soft.opaque_over(t_surf)),
                None,
            );

            // Subtle content lines inside mini viewport.
            let cx = rail_r.right() + scale_px(4, dpi);
            let cw = (pv.right() - scale_px(5, dpi) - cx).max(6);
            let l1_y = rail_r.y + scale_px(6, dpi);
            if l1_y + 3 < pv.bottom() {
                draw_rounded_rect(pm, Rect::new(cx, l1_y, cw, 2), 1.0, Some(t_muted_soft), None);
            }
            let l2_y = l1_y + scale_px(5, dpi);
            if l2_y + 3 < pv.bottom() {
                draw_rounded_rect(
                    pm,
                    Rect::new(cx, l2_y, (cw * 2 / 3).max(4), 2),
                    1.0,
                    Some(tok.accent),
                    None,
                );
            }

            // Re-stroke frame outline on top so inner strips stay crisp inside rounded corners.
            draw_rounded_rect(pm, pv, sw_r, None, Some((t_border, 1.0)));

            let check_space = if *selected { scale_px(22, dpi) } else { 0 };
            if *selected {
                let badge_sz = scale_px(16, dpi).max(12);
                let bx = r.right() - scale_px(8, dpi) - badge_sz;
                let by = r.y + (r.h - badge_sz) / 2;
                let br = Rect::new(bx, by, badge_sz, badge_sz);
                draw_rounded_rect(pm, br, badge_sz as f32 * 0.5, Some(theme.accent), None);
                draw_checkmark(
                    pm,
                    bx + badge_sz / 2,
                    by + badge_sz / 2,
                    badge_sz as f32 * 0.56,
                    theme.accent_fg(),
                );
            }

            let name_x = pv.right() + scale_px(8, dpi);
            let name_w = (r.right() - scale_px(8, dpi) - check_space - name_x).max(1);
            let code_h = scale_px(14, dpi).max(12);
            let name_h = scale_px(16, dpi).max(12);
            let block_h = code_h + scale_px(3, dpi) + name_h;
            let top_y = r.y + (r.h - block_h) / 2;

            let code_w = scale_px(if tok.code.len() > 2 { 30 } else { 24 }, dpi).min(name_w);
            let code_r = Rect::new(name_x, top_y, code_w, code_h);
            let code_pill_r = if tok.is_swiss() { 2.0 * dpi } else { 4.0 * dpi };
            let (code_bg, code_border, code_fg) = if *selected {
                (theme.accent, None, theme.accent_fg())
            } else {
                (pop_bg, Some((pop_border, 1.0)), theme.fg)
            };
            draw_rounded_rect(pm, code_r, code_pill_r, Some(code_bg), code_border);
            renderer.draw_text_line(
                pm,
                tok.code,
                code_r,
                8.5 * dpi,
                code_fg,
                true,
                true,
                TextAlign::Center,
                intersect_rect(code_r, eff_clip),
            );

            let mode_x = code_r.right() + scale_px(5, dpi);
            let mode_w = (name_x + name_w - mode_x).max(0);
            if mode_w >= scale_px(24, dpi) {
                let mode_tag = if tok.uses_mica {
                    if tok.is_dark { "Koyu · Cam" } else { "Açık · Cam" }
                } else if tok.is_dark {
                    "Koyu"
                } else {
                    "Açık"
                };
                let mode_r = Rect::new(mode_x, top_y, mode_w, code_h);
                renderer.draw_text_line(
                    pm,
                    mode_tag,
                    mode_r,
                    8.5 * dpi,
                    theme.muted_fg,
                    false,
                    false,
                    TextAlign::Left,
                    intersect_rect(mode_r, eff_clip),
                );
            }

            let name_r = Rect::new(name_x, top_y + code_h + scale_px(3, dpi), name_w, name_h);
            renderer.draw_text_line(
                pm,
                label,
                name_r,
                9.8 * dpi,
                if *selected { theme.fg } else { theme.muted_fg },
                false,
                *selected,
                TextAlign::Left,
                intersect_rect(name_r, eff_clip),
            );
        }
        RegionKind::TabHeader { label, active } => {
            let (bg, border, fg) = if *active {
                (accent_soft, accent_border, theme.fg)
            } else if hovered {
                (hover_bg, pop_border, theme.fg)
            } else {
                (input_bg, pop_border, theme.muted_fg)
            };
            draw_rounded_rect(pm, r, ctrl_r, Some(bg), Some((border, 1.0)));
            renderer.draw_text_line(pm, label, r, 10.5 * dpi, fg, false, *active, TextAlign::Center, eff_clip);
        }
        RegionKind::IconButton { icon } => {
            if hovered {
                draw_rounded_rect(pm, r, 6.0 * dpi, Some(hover_bg), None);
            }
            let icon_sz = scale_px(13, dpi).max(10) as u32;
            let ix = r.x + (r.w - icon_sz as i32) / 2;
            let iy = r.y + (r.h - icon_sz as i32) / 2;
            let tint = if hovered { theme.fg } else { theme.muted_fg };
            renderer.draw_icon(pm, *icon, icon_sz, tint, ix, iy, eff_clip, 1.0);
        }
        RegionKind::MenuRow {
            icon,
            label,
            shortcut,
            disabled,
            danger,
        } => {
            if hovered && !selected && !*disabled {
                draw_rounded_rect(pm, r, 6.0 * dpi, Some(hover_bg), None);
            }
            let icon_sz = scale_px(14, dpi).max(10) as u32;
            let ix = r.x + scale_px(8, dpi);
            let iy = r.y + (r.h - icon_sz as i32) / 2;
            let fg = if *disabled {
                theme.muted_fg
            } else if *danger && hovered {
                danger_red
            } else {
                theme.fg
            };
            let icon_tint = if *danger && hovered {
                danger_red
            } else if hovered && !*disabled {
                theme.accent
            } else {
                theme.muted_fg
            };
            let op = if *disabled { 0.45 } else { 1.0 };
            renderer.draw_icon(pm, *icon, icon_sz, icon_tint, ix, iy, eff_clip, op);

            let sc_w = if shortcut.is_empty() {
                0
            } else {
                scale_px(76, dpi)
            };
            let lbl_x = ix + icon_sz as i32 + scale_px(8, dpi);
            let lbl_r = Rect::new(lbl_x, r.y, (r.right() - scale_px(8, dpi) - sc_w - lbl_x).max(1), r.h);
            renderer.draw_text_line(pm, label, lbl_r, 11.2 * dpi, fg, false, false, TextAlign::Left, intersect_rect(lbl_r, eff_clip));
            if !shortcut.is_empty() {
                let sc_r = Rect::new(r.right() - scale_px(8, dpi) - sc_w, r.y, sc_w, r.h);
                renderer.draw_text_line(pm, shortcut, sc_r, 9.5 * dpi, theme.muted_fg, true, false, TextAlign::Right, intersect_rect(sc_r, eff_clip));
            }
        }
        RegionKind::WorkspaceMoveRow { badge, name } => {
            if hovered {
                draw_rounded_rect(pm, r, 6.0 * dpi, Some(hover_bg), None);
            }
            let b_w = scale_px(24, dpi);
            let b_h = scale_px(18, dpi);
            let b_r = Rect::new(r.x + scale_px(8, dpi), r.y + (r.h - b_h) / 2, b_w, b_h);
            draw_rounded_rect(pm, b_r, 4.0 * dpi, Some(input_bg), Some((pop_border, 1.0)));
            renderer.draw_text_line(pm, badge, b_r, 8.8 * dpi, theme.muted_fg, true, true, TextAlign::Center, intersect_rect(b_r, eff_clip));
            let tx_x = b_r.right() + scale_px(8, dpi);
            let tx_r = Rect::new(tx_x, r.y, (r.right() - scale_px(8, dpi) - tx_x).max(1), r.h);
            renderer.draw_text_line(pm, name, tx_r, 11.0 * dpi, theme.fg, false, false, TextAlign::Left, intersect_rect(tx_r, eff_clip));
        }
        RegionKind::ListRow {
            icon,
            title,
            subtitle,
            badge,
        } => {
            if hovered && !selected {
                draw_rounded_rect(pm, r, 6.0 * dpi, Some(hover_bg), None);
            }
            let icon_sz = scale_px(14, dpi).max(10) as u32;
            let ix = r.x + scale_px(8, dpi);
            let iy = r.y + (r.h - icon_sz as i32) / 2;
            renderer.draw_icon(pm, *icon, icon_sz, theme.muted_fg, ix, iy, eff_clip, 1.0);

            let badge_w = if badge.is_some() { scale_px(72, dpi) } else { 0 };
            let tx_x = ix + icon_sz as i32 + scale_px(8, dpi);
            let tx_w = (r.right() - scale_px(8, dpi) - badge_w - tx_x).max(1);
            let top_r = Rect::new(tx_x, r.y + scale_px(4, dpi), tx_w, scale_px(17, dpi));
            let sub_r = Rect::new(tx_x, top_r.bottom(), tx_w, scale_px(15, dpi));
            renderer.draw_text_line(pm, title, top_r, 11.0 * dpi, theme.fg, false, true, TextAlign::Left, intersect_rect(top_r, eff_clip));
            renderer.draw_text_line(pm, subtitle, sub_r, 9.5 * dpi, theme.muted_fg, true, false, TextAlign::Left, intersect_rect(sub_r, eff_clip));
            if let Some(b_text) = badge {
                let br = Rect::new(r.right() - scale_px(8, dpi) - badge_w, r.y + scale_px(11, dpi), badge_w, scale_px(18, dpi));
                draw_rounded_rect(pm, br, 9.0 * dpi, Some(input_bg), Some((pop_border, 1.0)));
                renderer.draw_text_line(pm, b_text, br, 8.8 * dpi, theme.muted_fg, false, false, TextAlign::Center, intersect_rect(br, eff_clip));
            }
        }
        RegionKind::AutocompleteRow {
            icon,
            title,
            url,
            badge,
        } => {
            if hovered && !selected {
                draw_rounded_rect(pm, r, 6.0 * dpi, Some(hover_bg), None);
            }
            let icon_sz = scale_px(13, dpi).max(10) as u32;
            let ix = r.x + scale_px(8, dpi);
            let iy = r.y + (r.h - icon_sz as i32) / 2;
            renderer.draw_icon(pm, *icon, icon_sz, theme.accent, ix, iy, eff_clip, 1.0);

            let badge_w = scale_px(56, dpi);
            let tx_x = ix + icon_sz as i32 + scale_px(8, dpi);
            let tx_w = (r.right() - scale_px(8, dpi) - badge_w - tx_x).max(1);
            let top_r = Rect::new(tx_x, r.y + scale_px(3, dpi), tx_w, scale_px(17, dpi));
            let sub_r = Rect::new(tx_x, top_r.bottom(), tx_w, scale_px(15, dpi));
            renderer.draw_text_line(pm, title, top_r, 11.0 * dpi, theme.fg, false, true, TextAlign::Left, intersect_rect(top_r, eff_clip));
            renderer.draw_text_line(pm, url, sub_r, 9.2 * dpi, theme.muted_fg, true, false, TextAlign::Left, intersect_rect(sub_r, eff_clip));

            let br = Rect::new(r.right() - scale_px(6, dpi) - badge_w, r.y + scale_px(10, dpi), badge_w, scale_px(18, dpi));
            draw_rounded_rect(pm, br, 9.0 * dpi, Some(input_bg), Some((pop_border, 1.0)));
            renderer.draw_text_line(pm, badge, br, 8.8 * dpi, theme.muted_fg, false, false, TextAlign::Center, intersect_rect(br, eff_clip));
        }
    }

    if selected {
        let focus_r = match kind {
            RegionKind::MenuRow { .. }
            | RegionKind::ListRow { .. }
            | RegionKind::AutocompleteRow { .. }
            | RegionKind::WorkspaceMoveRow { .. }
            | RegionKind::IconButton { .. } => 6.0 * dpi,
            RegionKind::TogglePill { .. } | RegionKind::Chip { .. } => r.h as f32 * 0.5,
            _ => ctrl_r,
        };
        let ring_color = match kind {
            RegionKind::PrimaryPill { .. } | RegionKind::TogglePill { on: true } => theme.fg,
            _ => theme.accent,
        };
        let ring_w = (2.0 * dpi).max(2.0);
        draw_rounded_rect(pm, r, focus_r, None, Some((ring_color, ring_w)));
    }
}

/// Renders the Find-in-Page popup background, match counter, case-sensitivity pill (`Aa`),
/// and prev/next/close SVG icon buttons.
#[allow(clippy::too_many_arguments)]
pub fn render_find_bar_bgra_ex(
    theme: &ThemeTokens,
    dpi_scale: f32,
    width: u32,
    height: u32,
    hovered_btn: Option<usize>,
    case_sensitive: bool,
    match_text: &str,
) -> Vec<u8> {
    let mut out = Vec::new();
    render_find_bar_bgra_ex_into(
        theme,
        dpi_scale,
        width,
        height,
        hovered_btn,
        case_sensitive,
        match_text,
        &mut out,
    );
    out
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_find_bar_bgra_ex_into(
    theme: &ThemeTokens,
    dpi_scale: f32,
    width: u32,
    height: u32,
    hovered_btn: Option<usize>,
    case_sensitive: bool,
    match_text: &str,
    out: &mut Vec<u8>,
) {
    if width == 0 || height == 0 {
        out.clear();
        return;
    }
    let Some(byte_len) = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
    else {
        out.clear();
        return;
    };
    let dpi = safe_dpi(dpi_scale);
    let fallback = if theme.is_dark {
        Color::hex(0x000000)
    } else {
        Color::hex(0xFFFFFF)
    };
    let base_bg = theme.bg.opaque_over(fallback);
    let pop_bg = theme.pop_bg.opaque_over(base_bg);
    let pop_border = theme.pop_border.opaque_over(pop_bg);
    let input_bg = theme.input_bg.opaque_over(pop_bg);
    let hover_bg = theme.hover.opaque_over(pop_bg);
    let accent_soft = theme.accent_soft.opaque_over(pop_bg);
    let accent_border = theme.accent_border.opaque_over(pop_bg);

    let full = Rect::new(0, 0, width as i32, height as i32);
    let (edit_r, counter_r, case_r, prev_r, next_r, close_r) =
        compute_find_bar_controls(width as i32, height as i32, dpi);
    let edit_outer = Rect::new(
        edit_r.x - scale_px(3, dpi),
        edit_r.y - scale_px(2, dpi),
        edit_r.w + scale_px(6, dpi),
        edit_r.h + scale_px(4, dpi),
    );
    let icon_sz = scale_px(13, dpi).max(10) as u32;

    POPUP_RENDERER.with(|cell| {
        let Ok(mut r) = cell.try_borrow_mut() else {
            return;
        };
        let PopupRenderer {
            chrome,
            pixmap,
            bgra,
            ..
        } = &mut *r;
        if !PopupRenderer::ensure_pixmap(pixmap, width, height) {
            out.clear();
            return;
        }
        let Some(px_buf) = pixmap.as_mut() else {
            out.clear();
            return;
        };
        let mut pm = px_buf.as_mut();
        draw_popover_glass_frame(&mut pm, full, 8.0 * dpi, theme, pop_bg, pop_border);
        draw_rounded_rect(
            &mut pm,
            edit_outer,
            5.0 * dpi,
            Some(input_bg),
            Some((pop_border, 1.0)),
        );

        if !match_text.is_empty() {
            let fg = if match_text == "0/0" {
                theme.danger_fg()
            } else {
                theme.muted_fg
            };
            chrome.draw_text_line(
                &mut pm,
                match_text,
                counter_r,
                9.5 * dpi,
                fg,
                true,
                false,
                TextAlign::Center,
                counter_r,
            );
        }

        let (case_bg, case_border, case_fg) = if case_sensitive {
            (accent_soft, Some((accent_border, 1.0)), theme.fg)
        } else if hovered_btn == Some(3) {
            (hover_bg, Some((pop_border, 1.0)), theme.fg)
        } else {
            (input_bg, Some((pop_border, 0.8)), theme.muted_fg)
        };
        draw_rounded_rect(&mut pm, case_r, 5.0 * dpi, Some(case_bg), case_border);
        chrome.draw_text_line(
            &mut pm,
            "Aa",
            case_r,
            10.0 * dpi,
            case_fg,
            false,
            case_sensitive,
            TextAlign::Center,
            case_r,
        );

        for (idx, (rect, icon)) in [
            (prev_r, IconId::Back),
            (next_r, IconId::Forward),
            (close_r, IconId::Close),
        ]
        .into_iter()
        .enumerate()
        {
            if hovered_btn == Some(idx) {
                draw_rounded_rect(&mut pm, rect, 5.0 * dpi, Some(hover_bg), None);
            }
            let ix = rect.x + (rect.w - icon_sz as i32) / 2;
            let iy = rect.y + (rect.h - icon_sz as i32) / 2;
            let tint = if hovered_btn == Some(idx) {
                theme.fg
            } else {
                theme.muted_fg
            };
            chrome.draw_icon(&mut pm, icon, icon_sz, tint, ix, iy, rect, 1.0);
        }

        PopupRenderer::copy_pixmap_to_bgra(px_buf, bgra, byte_len, out);
    });
}

/// Renders the Find-in-Page popup background and prev/next/close SVG icon buttons.
pub fn render_find_bar_bgra(
    theme: &ThemeTokens,
    dpi_scale: f32,
    width: u32,
    height: u32,
    hovered_btn: Option<usize>,
) -> Vec<u8> {
    render_find_bar_bgra_ex(theme, dpi_scale, width, height, hovered_btn, false, "")
}

pub(super) fn draw_checkmark(pm: &mut tiny_skia::PixmapMut<'_>, cx: i32, cy: i32, size: f32, color: Color) {
    let mut pb = tiny_skia::PathBuilder::new();
    let hs = size * 0.45;
    let fx = cx as f32;
    let fy = cy as f32;
    pb.move_to(fx - hs, fy);
    pb.line_to(fx - hs * 0.15, fy + hs * 0.72);
    pb.line_to(fx + hs, fy - hs * 0.65);
    let Some(path) = pb.finish() else {
        return;
    };
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(to_skia_color(color));
    paint.anti_alias = true;
    let stroke = tiny_skia::Stroke {
        width: (size * 0.18).max(1.5),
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

type PreviewCacheKey = (PathBuf, u64, u128, u32, u32);
const MAX_PREVIEW_CACHE_ENTRIES: usize = 8;

pub(super) fn load_preview_pixmap_cached<'a>(
    cache: &'a mut Vec<(PreviewCacheKey, tiny_skia::Pixmap)>,
    path: &Path,
    dst_w: u32,
    dst_h: u32,
) -> Option<&'a tiny_skia::Pixmap> {
    if dst_w == 0 || dst_h == 0 {
        return None;
    }
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_PREVIEW_FILE_BYTES {
        return None;
    }
    let modified_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let cache_key: PreviewCacheKey = (path.to_path_buf(), meta.len(), modified_ns, dst_w, dst_h);

    if let Some(pos) = cache.iter().position(|(k, _)| k == &cache_key) {
        let last = cache.len() - 1;
        if pos != last {
            let entry = cache.remove(pos);
            cache.push(entry);
        }
        return cache.last().map(|(_, pm)| pm);
    }

    let bytes = std::fs::read(path).ok()?;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1920);
    limits.max_image_height = Some(1080);
    limits.max_alloc = Some(16 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().ok()?;

    let resized = img
        .resize_to_fill(dst_w, dst_h, FilterType::Triangle)
        .to_rgba8();
    let mut pm = tiny_skia::Pixmap::new(dst_w, dst_h)?;
    let dst = pm.data_mut();
    for (s, d) in resized
        .as_raw()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(dst.as_chunks_mut::<4>().0.iter_mut())
    {
        d[0] = s[0];
        d[1] = s[1];
        d[2] = s[2];
        d[3] = 255;
    }

    if cache.len() >= MAX_PREVIEW_CACHE_ENTRIES {
        cache.remove(0);
    }
    cache.push((cache_key, pm));
    cache.last().map(|(_, pm)| pm)
}

pub(super) fn draw_rounded_pixmap(
    dst_pm: &mut tiny_skia::PixmapMut<'_>,
    src_pm: &tiny_skia::Pixmap,
    dst_rect: Rect,
    radius: f32,
) {
    let target = intersect_rect(
        dst_rect,
        Rect::new(0, 0, dst_pm.width() as i32, dst_pm.height() as i32),
    );
    if target.is_empty() {
        return;
    }
    let mut pb = tiny_skia::PathBuilder::new();
    let x = dst_rect.x as f32;
    let y = dst_rect.y as f32;
    let w = dst_rect.w as f32;
    let h = dst_rect.h as f32;
    let r = radius.clamp(0.0, w.min(h) * 0.5);
    let c = r * 0.552_284_8;
    let right = x + w;
    let bottom = y + h;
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
    let Some(path) = pb.finish() else {
        return;
    };
    let paint = tiny_skia::Paint {
        anti_alias: true,
        shader: tiny_skia::Pattern::new(
            src_pm.as_ref(),
            tiny_skia::SpreadMode::Pad,
            tiny_skia::FilterQuality::Bilinear,
            1.0,
            tiny_skia::Transform::from_translate(x, y),
        ),
        ..Default::default()
    };
    dst_pm.fill_path(
        &path,
        &paint,
        tiny_skia::FillRule::Winding,
        tiny_skia::Transform::identity(),
        None,
    );
}

fn draw_image_preview_letterboxed(
    dst_pm: &mut tiny_skia::PixmapMut<'_>,
    src_w: u32,
    src_h: u32,
    rgba: &[u8],
    frame: Rect,
    frame_radius: f32,
) -> bool {
    if src_w == 0 || src_h == 0 || frame.w <= 2 || frame.h <= 2 {
        return false;
    }
    let expected = (src_w as usize)
        .checked_mul(src_h as usize)
        .and_then(|px| px.checked_mul(4));
    if expected != Some(rgba.len()) {
        return false;
    }
    let Some(src_pm) = tiny_skia::PixmapRef::from_bytes(rgba, src_w, src_h) else {
        return false;
    };
    let inner_w = (frame.w - 2) as f32;
    let inner_h = (frame.h - 2) as f32;
    let scale = (inner_w / src_w as f32).min(inner_h / src_h as f32);
    if !scale.is_finite() || scale <= 0.0 {
        return false;
    }
    let draw_w = (src_w as f32 * scale).max(1.0);
    let draw_h = (src_h as f32 * scale).max(1.0);
    let x = (frame.x + 1) as f32 + (inner_w - draw_w) * 0.5;
    let y = (frame.y + 1) as f32 + (inner_h - draw_h) * 0.5;
    let right = x + draw_w;
    let bottom = y + draw_h;
    let r = (frame_radius - 1.0).clamp(0.0, draw_w.min(draw_h) * 0.5);
    let c = r * 0.552_284_8;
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
    let Some(path) = pb.finish() else {
        return false;
    };
    let paint = tiny_skia::Paint {
        anti_alias: true,
        shader: tiny_skia::Pattern::new(
            src_pm,
            tiny_skia::SpreadMode::Pad,
            tiny_skia::FilterQuality::Bilinear,
            1.0,
            tiny_skia::Transform::from_scale(scale, scale).post_translate(x, y),
        ),
        ..Default::default()
    };
    dst_pm.fill_path(
        &path,
        &paint,
        tiny_skia::FillRule::Winding,
        tiny_skia::Transform::identity(),
        None,
    );
    true
}

