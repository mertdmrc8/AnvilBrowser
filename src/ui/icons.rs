use std::collections::HashMap;

use crate::theme::Color;

pub const MAX_ICON_CACHE_ENTRIES: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconId {
    Sidebar,
    Back,
    Forward,
    Reload,
    Home,
    Star,
    Lock,
    LockWarn,
    Key,
    Shield,
    Split,
    Swap,
    Plus,
    Close,
    Settings,
    Menu,
    Globe,
    Audio,
    Mute,
    Download,
    Camera,
    Stop,
    Bolt,
    Pin,
    Sleep,
    WinMin,
    WinMax,
    WinRestore,
    WinClose,
    WsGeneral,
    WsVideo,
    WsGame,
    Folder,
    ChevronDown,
    Reader,
    MediaHub,
}

impl IconId {
    pub const ALL: [IconId; 36] = [
        IconId::Sidebar,
        IconId::Back,
        IconId::Forward,
        IconId::Reload,
        IconId::Home,
        IconId::Star,
        IconId::Lock,
        IconId::LockWarn,
        IconId::Key,
        IconId::Shield,
        IconId::Split,
        IconId::Swap,
        IconId::Plus,
        IconId::Close,
        IconId::Settings,
        IconId::Menu,
        IconId::Globe,
        IconId::Audio,
        IconId::Mute,
        IconId::Download,
        IconId::Camera,
        IconId::Stop,
        IconId::Bolt,
        IconId::Pin,
        IconId::Sleep,
        IconId::WinMin,
        IconId::WinMax,
        IconId::WinRestore,
        IconId::WinClose,
        IconId::WsGeneral,
        IconId::WsVideo,
        IconId::WsGame,
        IconId::Folder,
        IconId::ChevronDown,
        IconId::Reader,
        IconId::MediaHub,
    ];

    pub fn svg_source(self) -> &'static str {
        match self {
            IconId::Sidebar => include_str!("../../assets/icons/sidebar.svg"),
            IconId::Back => include_str!("../../assets/icons/back.svg"),
            IconId::Forward => include_str!("../../assets/icons/forward.svg"),
            IconId::Reload => include_str!("../../assets/icons/reload.svg"),
            IconId::Home => include_str!("../../assets/icons/home.svg"),
            IconId::Star => include_str!("../../assets/icons/star.svg"),
            IconId::Lock => include_str!("../../assets/icons/lock.svg"),
            IconId::LockWarn => include_str!("../../assets/icons/lock_warn.svg"),
            IconId::Key => include_str!("../../assets/icons/key.svg"),
            IconId::Shield => include_str!("../../assets/icons/shield.svg"),
            IconId::Split => include_str!("../../assets/icons/split.svg"),
            IconId::Swap => include_str!("../../assets/icons/swap.svg"),
            IconId::Plus => include_str!("../../assets/icons/plus.svg"),
            IconId::Close => include_str!("../../assets/icons/close.svg"),
            IconId::Settings => include_str!("../../assets/icons/settings.svg"),
            IconId::Menu => include_str!("../../assets/icons/menu.svg"),
            IconId::Globe => include_str!("../../assets/icons/globe.svg"),
            IconId::Audio => include_str!("../../assets/icons/audio.svg"),
            IconId::Mute => include_str!("../../assets/icons/mute.svg"),
            IconId::Download => include_str!("../../assets/icons/download.svg"),
            IconId::Camera => include_str!("../../assets/icons/camera.svg"),
            IconId::Stop => include_str!("../../assets/icons/stop.svg"),
            IconId::Bolt => include_str!("../../assets/icons/bolt.svg"),
            IconId::Pin => include_str!("../../assets/icons/pin.svg"),
            IconId::Sleep => include_str!("../../assets/icons/sleep.svg"),
            IconId::WinMin => include_str!("../../assets/icons/win_min.svg"),
            IconId::WinMax => include_str!("../../assets/icons/win_max.svg"),
            IconId::WinRestore => include_str!("../../assets/icons/win_restore.svg"),
            IconId::WinClose => include_str!("../../assets/icons/win_close.svg"),
            IconId::WsGeneral => include_str!("../../assets/icons/ws_general.svg"),
            IconId::WsVideo => include_str!("../../assets/icons/ws_video.svg"),
            IconId::WsGame => include_str!("../../assets/icons/ws_game.svg"),
            IconId::Folder => include_str!("../../assets/icons/folder.svg"),
            IconId::ChevronDown => include_str!("../../assets/icons/chevron_down.svg"),
            IconId::Reader => include_str!("../../assets/icons/reader.svg"),
            IconId::MediaHub => include_str!("../../assets/icons/media_hub.svg"),
        }
    }
}

/// Color-independent rasterized alpha coverage mask for a single `(IconId, size_px)` pair.
pub struct IconMask {
    pub size: u32,
    pub alpha: Vec<u8>,
}

pub struct IconCache {
    masks: HashMap<(IconId, u32), IconMask>,
}

impl Default for IconCache {
    fn default() -> Self {
        Self::new()
    }
}

impl IconCache {
    pub fn new() -> Self {
        Self {
            masks: HashMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.masks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.masks.is_empty()
    }

    /// Returns a cached color-independent alpha coverage mask for `(id, clamped size_px)`.
    ///
    /// Rasterizes the SVG once in white (`#FFFFFF`) via `resvg` and retains only the alpha
    /// coverage bytes so hover/theme tint animations never re-parse SVG XML or thrash the cache.
    pub fn get_mask(&mut self, id: IconId, size_px: u32) -> Option<&IconMask> {
        let size = size_px.clamp(1, 256);
        let key = (id, size);
        if !self.masks.contains_key(&key) {
            if self.masks.len() >= MAX_ICON_CACHE_ENTRIES {
                self.masks.clear();
            }
            let mask = rasterize_svg_icon_mask(id.svg_source(), size)?;
            self.masks.insert(key, mask);
        }
        self.masks.get(&key)
    }

    /// Returns a premultiplied-RGBA pixmap tinted with `tint`, synthesized directly from the
    /// cached color-independent alpha mask without re-parsing SVG XML.
    pub fn get_pixmap(
        &mut self,
        id: IconId,
        size_px: u32,
        tint: Color,
    ) -> Option<tiny_skia::Pixmap> {
        let mask = self.get_mask(id, size_px)?;
        let mut pixmap = tiny_skia::Pixmap::new(mask.size, mask.size)?;
        let tint_a = tint.a as u32;
        if tint_a > 0 {
            for (&cov, dst) in mask
                .alpha
                .iter()
                .zip(pixmap.data_mut().as_chunks_mut::<4>().0.iter_mut())
            {
                if cov == 0 {
                    continue;
                }
                let sa = (cov as u32 * tint_a + 127) / 255;
                if sa == 0 {
                    continue;
                }
                dst[0] = ((tint.r as u32 * sa + 127) / 255) as u8;
                dst[1] = ((tint.g as u32 * sa + 127) / 255) as u8;
                dst[2] = ((tint.b as u32 * sa + 127) / 255) as u8;
                dst[3] = sa as u8;
            }
        }
        Some(pixmap)
    }
}

fn rasterize_svg_icon_mask(svg_src: &str, size: u32) -> Option<IconMask> {
    let white_svg = svg_src.replace("currentColor", "#FFFFFF");
    let opt = resvg::usvg::Options::default();
    let resolvers = resvg::usvg::Resolvers::default();
    let tree = resvg::usvg::Tree::from_str(&white_svg, &opt, &resolvers).ok()?;

    let svg_size = tree.size();
    let svg_w = svg_size.width();
    let svg_h = svg_size.height();
    if !svg_w.is_finite() || !svg_h.is_finite() || svg_w <= 0.0 || svg_h <= 0.0 {
        return None;
    }

    let mut pixmap = tiny_skia::Pixmap::new(size, size)?;
    let target = size as f32;
    let scale = (target / svg_w).min(target / svg_h);
    let tx = (target - svg_w * scale) * 0.5;
    let ty = (target - svg_h * scale) * 0.5;
    let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(tx, ty);

    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let alpha: Vec<u8> = pixmap
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|px| px[3])
        .collect();

    Some(IconMask { size, alpha })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_assets_have_no_emojis_and_use_1_8_stroke() {
        assert_eq!(IconId::ALL.len(), 36);
        for id in IconId::ALL {
            let src = id.svg_source();
            assert!(
                src.is_ascii(),
                "{id:?} SVG must be pure ASCII (zero emojis)"
            );
            assert!(
                src.contains("viewBox=\"0 0 24 24\""),
                "{id:?} SVG missing viewBox"
            );
            assert!(
                src.contains("stroke=\"currentColor\""),
                "{id:?} SVG missing currentColor stroke"
            );
            assert!(
                src.contains("stroke-width=\"1.8\""),
                "{id:?} SVG missing 1.8 stroke width"
            );
        }
    }

    #[test]
    fn every_svg_icon_rasterizes_with_nonzero_pixels() {
        let mut cache = IconCache::new();
        let emerald = Color::hex(0x22C55E);

        for id in IconId::ALL {
            for size in [16u32, 24, 32] {
                let pm = cache
                    .get_pixmap(id, size, emerald)
                    .unwrap_or_else(|| panic!("{id:?} failed to rasterize at {size}px"));
                assert_eq!(pm.width(), size);
                assert_eq!(pm.height(), size);

                let mut lit_pixels = 0usize;
                let mut tinted_ok = false;
                for px in pm.pixels() {
                    if px.alpha() > 0 {
                        lit_pixels += 1;
                        assert!(px.red() <= px.alpha());
                        assert!(px.green() <= px.alpha());
                        assert!(px.blue() <= px.alpha());
                        if px.alpha() >= 64 && px.green() > px.red() && px.green() > px.blue() {
                            tinted_ok = true;
                        }
                    }
                }
                assert!(lit_pixels > 0, "{id:?} rasterized empty at {size}px");
                assert!(tinted_ok, "{id:?} did not apply emerald tint at {size}px");
            }
        }

        // Cache hit preserves exact count and returns valid pixmap.
        let count_before_hit = cache.len();
        assert!(cache.get_pixmap(IconId::Shield, 24, emerald).is_some());
        assert_eq!(cache.len(), count_before_hit);

        // Translucent tint must respect alpha and keep premultiplied invariant.
        let translucent = Color::rgba(0xFF, 0xFF, 0xFF, 0x80);
        let pm_alpha = cache.get_pixmap(IconId::Shield, 24, translucent).unwrap();
        let max_alpha = pm_alpha.pixels().iter().map(|p| p.alpha()).max().unwrap_or(0);
        assert!(max_alpha > 0 && max_alpha <= 0x80, "max_alpha={max_alpha}");
        for px in pm_alpha.pixels() {
            assert!(px.red() <= px.alpha());
            assert!(px.green() <= px.alpha());
            assert!(px.blue() <= px.alpha());
        }

        // Clamping checks for 0 and huge sizes.
        let pm_zero = cache.get_pixmap(IconId::Plus, 0, emerald).unwrap();
        assert_eq!((pm_zero.width(), pm_zero.height()), (1, 1));
        let pm_huge = cache.get_pixmap(IconId::Plus, 9999, emerald).unwrap();
        assert_eq!((pm_huge.width(), pm_huge.height()), (256, 256));

        // Color-independent alpha-mask cache must not grow across arbitrary tint variations.
        let len_before_tints = cache.len();
        for i in 0..(MAX_ICON_CACHE_ENTRIES + 40) {
            let tint = Color::rgba((i & 0xFF) as u8, ((i >> 8) & 0xFF) as u8, 0x80, 0xFF);
            let _ = cache.get_pixmap(IconId::Globe, 16, tint);
        }
        assert_eq!(
            cache.len(),
            len_before_tints,
            "tint variations must reuse cached (IconId, size) alpha mask without growing cache"
        );

        // Cache cap eviction check across > MAX_ICON_CACHE_ENTRIES distinct sizes.
        for sz in 1..=(MAX_ICON_CACHE_ENTRIES as u32 + 32) {
            let _ = cache.get_mask(IconId::Globe, sz);
        }
        assert!(
            cache.len() <= MAX_ICON_CACHE_ENTRIES,
            "cache exceeded cap: {} > {}",
            cache.len(),
            MAX_ICON_CACHE_ENTRIES
        );
    }
}
