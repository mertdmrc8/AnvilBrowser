use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use cosmic_text::{
    Align, Attrs, Buffer, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics, Shaping,
    SwashCache, SwashContent, Weight, Wrap,
};

use crate::theme::Color;
use crate::ui::layout::Rect;


use super::*;

thread_local! {
    static SHARED_UI_TEXT_PAINTER: Rc<RefCell<TextPainter>> =
        Rc::new(RefCell::new(TextPainter::new()));
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct TextCacheKey {
    text: String,
    font_px_tenths: u32,
    bold: bool,
    mono: bool,
    max_width: i32,
}

pub(super) struct CachedTextMask {
    width: i32,
    height: i32,
    offset_x: i32,
    offset_y: i32,
    line_w: f32,
    line_height: f32,
    line_y: f32,
    coverage: Vec<u8>,
    last_used: u64,
}

pub(super) struct TextPainter {
    font_system: FontSystem,
    swash_cache: SwashCache,
    buffer: Buffer,
    ui_family_name: Option<&'static str>,
    mono_family_name: Option<&'static str>,
    pub(super) cache: HashMap<TextCacheKey, CachedTextMask>,
    access_seq: u64,
    #[cfg(test)]
    pub(super) cache_hits: usize,
    #[cfg(test)]
    pub(super) cache_misses: usize,
}

impl TextPainter {
    pub(super) fn shared_ui_thread() -> Rc<RefCell<Self>> {
        SHARED_UI_TEXT_PAINTER.with(Rc::clone)
    }

    pub(super) fn new() -> Self {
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
            cache: HashMap::new(),
            access_seq: 0,
            #[cfg(test)]
            cache_hits: 0,
            #[cfg(test)]
            cache_misses: 0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_line(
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
        let font_px_tenths = (font_size * 10.0).round() as u32;
        let can_cache = text.len() <= MAX_TEXT_CACHE_STRING_BYTES;
        let cache_key = if can_cache {
            Some(TextCacheKey {
                text: text.to_string(),
                font_px_tenths,
                bold,
                mono: monospace,
                max_width: rect.w,
            })
        } else {
            None
        };

        let pm_w = pixmap.width() as i32;
        let data = pixmap.data_mut();

        if let Some(ref key) = cache_key {
            if let Some(cached) = self.cache.get_mut(key) {
                self.access_seq = self.access_seq.wrapping_add(1);
                cached.last_used = self.access_seq;
                #[cfg(test)]
                {
                    self.cache_hits += 1;
                }
                blit_cached_text_mask(data, pm_w, cached, rect, align, color, eff_clip);
                return;
            }
        }

        #[cfg(test)]
        {
            self.cache_misses += 1;
        }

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

        if let Some(run) = self.buffer.layout_runs().next() {
            let mut has_color_glyph = false;
            struct MaskGlyphPiece {
                lx: i32,
                ly: i32,
                w: i32,
                h: i32,
                is_subpixel: bool,
                data: Vec<u8>,
            }
            let mut mask_pieces: Vec<MaskGlyphPiece> = Vec::new();
            let mut min_x = i32::MAX;
            let mut min_y = i32::MAX;
            let mut max_x = i32::MIN;
            let mut max_y = i32::MIN;

            let origin_x = match align {
                TextAlign::Left => rect.x as f32,
                TextAlign::Center => rect.x as f32 + (rect.w as f32 - run.line_w) * 0.5,
                TextAlign::Right => rect.right() as f32 - run.line_w,
            };
            let line_top = rect.y as f32 + (rect.h as f32 - run.line_height) * 0.5;
            let baseline_y = line_top + run.line_y;

            if can_cache {
                for glyph in run.glyphs {
                    let phys_local = glyph.physical((0.0, 0.0), 1.0);
                    let Some(image) = self
                        .swash_cache
                        .get_image(&mut self.font_system, phys_local.cache_key)
                        .as_ref()
                    else {
                        continue;
                    };
                    let gw = image.placement.width as i32;
                    let gh = image.placement.height as i32;
                    if gw <= 0 || gh <= 0 {
                        continue;
                    }
                    match image.content {
                        SwashContent::Color => {
                            has_color_glyph = true;
                            break;
                        }
                        SwashContent::Mask => {
                            let lx = phys_local.x + image.placement.left;
                            let ly = phys_local.y - image.placement.top;
                            min_x = min_x.min(lx);
                            min_y = min_y.min(ly);
                            max_x = max_x.max(lx + gw);
                            max_y = max_y.max(ly + gh);
                            mask_pieces.push(MaskGlyphPiece {
                                lx,
                                ly,
                                w: gw,
                                h: gh,
                                is_subpixel: false,
                                data: image.data.clone(),
                            });
                        }
                        SwashContent::SubpixelMask => {
                            let lx = phys_local.x + image.placement.left;
                            let ly = phys_local.y - image.placement.top;
                            min_x = min_x.min(lx);
                            min_y = min_y.min(ly);
                            max_x = max_x.max(lx + gw);
                            max_y = max_y.max(ly + gh);
                            mask_pieces.push(MaskGlyphPiece {
                                lx,
                                ly,
                                w: gw,
                                h: gh,
                                is_subpixel: true,
                                data: image.data.clone(),
                            });
                        }
                    }
                }
            } else {
                has_color_glyph = true;
            }

            if !has_color_glyph && min_x < max_x && min_y < max_y {
                let bw = max_x - min_x;
                let bh = max_y - min_y;
                if let Some(area) = (bw as usize).checked_mul(bh as usize) {
                    if area <= MAX_TEXT_CACHE_PIXELS {
                        let mut coverage = vec![0u8; area];
                        for piece in mask_pieces {
                            let pw = piece.w as usize;
                            for py in 0..piece.h {
                                let dy = (piece.ly - min_y + py) as usize;
                                for px in 0..piece.w {
                                    let dx = (piece.lx - min_x + px) as usize;
                                    let cov = if piece.is_subpixel {
                                        let off = (py as usize * pw + px as usize) * 4;
                                        piece
                                            .data
                                            .get(off..off + 3)
                                            .map_or(0, |rgb| {
                                                ((rgb[0] as u32 + rgb[1] as u32 + rgb[2] as u32) / 3)
                                                    as u8
                                            })
                                    } else {
                                        piece
                                            .data
                                            .get(py as usize * pw + px as usize)
                                            .copied()
                                            .unwrap_or(0)
                                    };
                                    let idx = dy * bw as usize + dx;
                                    if cov > coverage[idx] {
                                        coverage[idx] = cov;
                                    }
                                }
                            }
                        }
                        self.access_seq = self.access_seq.wrapping_add(1);
                        let mask = CachedTextMask {
                            width: bw,
                            height: bh,
                            offset_x: min_x,
                            offset_y: min_y,
                            line_w: run.line_w,
                            line_height: run.line_height,
                            line_y: run.line_y,
                            coverage,
                            last_used: self.access_seq,
                        };
                        blit_cached_text_mask(data, pm_w, &mask, rect, align, color, eff_clip);
                        if let Some(key) = cache_key {
                            if self.cache.len() >= MAX_TEXT_CACHE_ENTRIES {
                                let target_evict = MAX_TEXT_CACHE_ENTRIES / 2;
                                let mut ages: Vec<u64> =
                                    self.cache.values().map(|v| v.last_used).collect();
                                if ages.len() > target_evict {
                                    let (_, &mut cutoff, _) =
                                        ages.select_nth_unstable(target_evict);
                                    self.cache.retain(|_, v| v.last_used > cutoff);
                                }
                            }
                            self.cache.insert(key, mask);
                        }
                        return;
                    }
                }
            }

            // Fallback path for color glyphs, uncached long strings, or empty runs.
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

    pub(super) fn measure_wrapped_height(
        &mut self,
        text: &str,
        max_width: i32,
        font_size_px: f32,
        bold: bool,
        line_height_mult: f32,
    ) -> i32 {
        if text.is_empty() || max_width <= 0 {
            return 0;
        }
        let font_size = if font_size_px.is_finite() {
            font_size_px.clamp(6.0, 256.0)
        } else {
            12.0
        };
        let mult = if line_height_mult.is_finite() {
            line_height_mult.clamp(1.0, 2.5)
        } else {
            1.4
        };
        let line_height = (font_size * mult).max(font_size + 2.0);
        let family = self.ui_family_name.map_or(Family::SansSerif, Family::Name);
        let weight = if bold { Weight::SEMIBOLD } else { Weight::NORMAL };
        let attrs = Attrs::new().family(family).weight(weight);

        self.buffer
            .set_metrics(Metrics::new(font_size, line_height));
        self.buffer.set_wrap(Wrap::WordOrGlyph);
        self.buffer.set_ellipsize(Ellipsize::None);
        self.buffer.set_size(Some(max_width as f32), None);
        self.buffer
            .set_text(text, &attrs, Shaping::Advanced, Some(Align::Left));
        self.buffer.shape_until_scroll(&mut self.font_system, false);

        let mut max_bottom = 0.0f32;
        for run in self.buffer.layout_runs() {
            max_bottom = max_bottom.max(run.line_top + run.line_height);
        }
        max_bottom.ceil().max(line_height.ceil()) as i32
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_wrapped(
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
        let mult = if line_height_mult.is_finite() {
            line_height_mult.clamp(1.0, 2.5)
        } else {
            1.4
        };
        let line_height = (font_size * mult).max(font_size + 2.0);
        let family = self.ui_family_name.map_or(Family::SansSerif, Family::Name);
        let weight = if bold { Weight::SEMIBOLD } else { Weight::NORMAL };
        let attrs = Attrs::new().family(family).weight(weight);

        self.buffer
            .set_metrics(Metrics::new(font_size, line_height));
        self.buffer.set_wrap(Wrap::WordOrGlyph);
        self.buffer.set_ellipsize(Ellipsize::None);
        self.buffer.set_size(Some(rect.w as f32), None);
        self.buffer
            .set_text(text, &attrs, Shaping::Advanced, Some(Align::Left));
        self.buffer.shape_until_scroll(&mut self.font_system, false);

        let pm_w = pixmap.width() as i32;
        let data = pixmap.data_mut();

        for run in self.buffer.layout_runs() {
            let line_top = rect.y as f32 - scroll_y as f32 + run.line_top;
            if line_top + run.line_height < eff_clip.y as f32 || line_top > eff_clip.bottom() as f32
            {
                continue;
            }
            let baseline_y = line_top + run.line_y;
            let origin_x = rect.x as f32;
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

pub(super) fn blit_cached_text_mask(
    data: &mut [u8],
    pm_w: i32,
    mask: &CachedTextMask,
    rect: Rect,
    align: TextAlign,
    color: Color,
    eff_clip: Rect,
) {
    let origin_x = match align {
        TextAlign::Left => rect.x as f32,
        TextAlign::Center => rect.x as f32 + (rect.w as f32 - mask.line_w) * 0.5,
        TextAlign::Right => rect.right() as f32 - mask.line_w,
    };
    let line_top = rect.y as f32 + (rect.h as f32 - mask.line_height) * 0.5;
    let baseline_y = line_top + mask.line_y;
    let gx = origin_x.round() as i32 + mask.offset_x;
    let gy = baseline_y.round() as i32 + mask.offset_y;
    blend_mask_glyph(
        data,
        pm_w,
        gx,
        gy,
        mask.width,
        mask.height,
        &mask.coverage,
        color,
        eff_clip,
    );
}

pub(super) fn pick_font_family(font_system: &FontSystem, candidates: &[&'static str]) -> Option<&'static str> {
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


pub(super) fn blit_pixmap_clipped(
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
pub(super) fn blend_mask_glyph(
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

pub(super) fn is_color_outline_source(source: &impl std::fmt::Debug) -> bool {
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
pub(super) fn blend_color_glyph(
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
pub(super) fn blend_subpixel_glyph(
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
pub(super) fn blend_premul_over(dst: &mut [u8], src: [u8; 4]) {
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
