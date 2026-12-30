use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn hex(rgb: u32) -> Self {
        Self::rgba(
            ((rgb >> 16) & 0xFF) as u8,
            ((rgb >> 8) & 0xFF) as u8,
            (rgb & 0xFF) as u8,
            0xFF,
        )
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Composites `self` over an opaque backdrop `bg` using source-over alpha blending.
    ///
    /// Invariant: `bg` must already be opaque (`bg.a == 0xFF`); translucent themes
    /// (the D5 Sunset Glass family with `uses_mica == true`) must paint `bg` first
    /// across the window backdrop before layering `surface`, `input_bg`, `tab_active`,
    /// or `pop_bg`.
    pub fn opaque_over(self, bg: Color) -> Color {
        if self.a == 0xFF {
            return self;
        }
        let alpha = self.a as f32 / 255.0;
        let inv = 1.0 - alpha;
        let blend = |fg_ch: u8, bg_ch: u8| -> u8 {
            (fg_ch as f32 * alpha + bg_ch as f32 * inv)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Color {
            r: blend(self.r, bg.r),
            g: blend(self.g, bg.g),
            b: blend(self.b, bg.b),
            a: 0xFF,
        }
    }

    pub fn to_hex_rgb(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThemeFamily {
    SwissEditorial,
    SunsetGlass,
}

impl ThemeFamily {
    pub fn label(self) -> &'static str {
        match self {
            ThemeFamily::SwissEditorial => "D1 · Swiss Editorial",
            ThemeFamily::SunsetGlass => "D5 · Sunset Glass",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ThemeId {
    #[serde(rename = "swiss-ink")]
    SwissInk,
    #[serde(rename = "swiss-nocturne")]
    SwissNocturne,
    #[serde(rename = "swiss-blueprint")]
    SwissBlueprint,
    #[serde(rename = "swiss-newsprint")]
    SwissNewsprint,
    #[default]
    #[serde(rename = "sunset-glass")]
    SunsetGlass,
    #[serde(rename = "dawn-apricot-glass")]
    DawnApricotGlass,
    #[serde(rename = "velvet-espresso-glass")]
    VelvetEspressoGlass,
    #[serde(rename = "dusk-split-glass")]
    DuskSplitGlass,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemeTokens {
    pub id: ThemeId,
    pub family: ThemeFamily,
    pub code: &'static str,
    pub name: &'static str,
    pub is_dark: bool,
    pub uses_mica: bool,
    pub bg: Color,
    pub surface: Color,
    pub fg: Color,
    pub muted_fg: Color,
    pub border: Color,
    pub input_bg: Color,
    pub hover: Color,
    pub tab_active: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub accent_border: Color,
    pub pop_bg: Color,
    pub pop_border: Color,
    pub url_radius: f32,
    pub ctrl_radius: f32,
    pub canvas_radius: f32,
}

impl ThemeTokens {
    pub fn is_swiss(&self) -> bool {
        self.family == ThemeFamily::SwissEditorial
    }

    /// Returns a 1px top-edge specular rim highlight for Sunset Glass themes,
    /// and fully transparent (`a == 0`) for D1 Swiss Editorial themes.
    pub fn specular_top(&self) -> Color {
        if self.is_swiss() {
            return Color::rgba(0, 0, 0, 0);
        }
        match self.id {
            ThemeId::SunsetGlass => Color::rgba(0xFF, 0xE0, 0xC6, 0x38),
            ThemeId::DawnApricotGlass => Color::rgba(0xFF, 0xFF, 0xFF, 0xD9),
            ThemeId::VelvetEspressoGlass => Color::rgba(0xFA, 0xDF, 0xBA, 0x36),
            ThemeId::DuskSplitGlass => Color::rgba(0xFF, 0xE1, 0xD7, 0x38),
            _ => Color::rgba(0, 0, 0, 0),
        }
    }

    /// Returns the primary atmospheric glow hue for D5 Sunset Glass themes,
    /// and fully transparent (`a == 0`) for D1 Swiss Editorial themes.
    pub fn ambient_glow(&self) -> Color {
        if self.is_swiss() {
            return Color::rgba(0, 0, 0, 0);
        }
        let alpha = if self.is_dark { 0x24 } else { 0x1A };
        Color::rgba(self.accent.r, self.accent.g, self.accent.b, alpha)
    }

    /// Returns the secondary dual-glow hue for D5 Sunset Glass themes,
    /// and fully transparent (`a == 0`) for D1 Swiss Editorial themes.
    pub fn secondary_glow(&self) -> Color {
        if self.is_swiss() {
            return Color::rgba(0, 0, 0, 0);
        }
        match self.id {
            ThemeId::SunsetGlass => Color::rgba(0xE1, 0x1D, 0x48, 0x18),
            ThemeId::DawnApricotGlass => Color::rgba(0xE1, 0x1D, 0x48, 0x12),
            ThemeId::VelvetEspressoGlass => Color::rgba(0xB4, 0x53, 0x09, 0x1A),
            ThemeId::DuskSplitGlass => Color::rgba(0xA8, 0x55, 0xF7, 0x1E),
            _ => Color::rgba(0, 0, 0, 0),
        }
    }

    /// Returns high-contrast foreground ink intended for solid `accent` fills (e.g. badges).
    pub fn accent_fg(&self) -> Color {
        match self.id {
            ThemeId::SwissInk => Color::hex(0xFFFFFF),
            ThemeId::SwissNocturne => Color::hex(0x111110),
            ThemeId::SwissBlueprint => Color::hex(0xFFFFFF),
            ThemeId::SwissNewsprint => Color::hex(0xFFFFFF),
            ThemeId::SunsetGlass => Color::hex(0x1A0C14),
            ThemeId::DawnApricotGlass => Color::hex(0x1A0C10),
            ThemeId::VelvetEspressoGlass => Color::hex(0x180F0C),
            ThemeId::DuskSplitGlass => Color::hex(0x180F20),
        }
    }

    /// Returns a WCAG AA (`>= 4.5:1`) danger/error foreground color tuned for light vs dark themes.
    pub fn danger_fg(&self) -> Color {
        if self.is_dark {
            Color::hex(0xFCA5A5)
        } else {
            Color::hex(0xB91C1C)
        }
    }
}

const ALL_THEMES: [ThemeTokens; 8] = [
    // --- D1 · Swiss Editorial family (4 themes, opaque, zero sheen/glow) ---
    ThemeTokens {
        id: ThemeId::SwissInk,
        family: ThemeFamily::SwissEditorial,
        code: "D1",
        name: "Swiss Editorial Ink",
        is_dark: false,
        uses_mica: false,
        bg: Color::hex(0xF4F2ED),
        surface: Color::hex(0xFAF9F6),
        fg: Color::hex(0x141413),
        muted_fg: Color::hex(0x595853),
        border: Color::hex(0xD6D3CB),
        input_bg: Color::hex(0xFAF9F6),
        hover: Color::hex(0xEAE7DF),
        tab_active: Color::hex(0xFAF9F6),
        // Tuned from spec #E63900 (4.24:1 vs #FFFFFF) to #D63500 (4.81:1 vs #FFFFFF) for WCAG AA.
        accent: Color::hex(0xD63500),
        accent_soft: Color::rgba(0xD6, 0x35, 0x00, 0x1A),
        accent_border: Color::rgba(0xD6, 0x35, 0x00, 0x7A),
        pop_bg: Color::hex(0xFAF9F6),
        pop_border: Color::hex(0xD6D3CB),
        url_radius: 4.0,
        ctrl_radius: 4.0,
        canvas_radius: 0.0,
    },
    ThemeTokens {
        id: ThemeId::SwissNocturne,
        family: ThemeFamily::SwissEditorial,
        code: "D1a",
        name: "Swiss Obsidian Nocturne",
        is_dark: true,
        uses_mica: false,
        bg: Color::hex(0x111110),
        surface: Color::hex(0x171715),
        fg: Color::hex(0xF2EFE9),
        muted_fg: Color::hex(0x98958C),
        border: Color::hex(0x2C2B27),
        input_bg: Color::hex(0x171715),
        hover: Color::hex(0x1E1E1B),
        tab_active: Color::hex(0x171715),
        accent: Color::hex(0xFF4500),
        accent_soft: Color::rgba(0xFF, 0x45, 0x00, 0x24),
        accent_border: Color::rgba(0xFF, 0x45, 0x00, 0x80),
        pop_bg: Color::hex(0x171715),
        pop_border: Color::hex(0x2C2B27),
        url_radius: 4.0,
        ctrl_radius: 4.0,
        canvas_radius: 0.0,
    },
    ThemeTokens {
        id: ThemeId::SwissBlueprint,
        family: ThemeFamily::SwissEditorial,
        code: "D1b",
        name: "Swiss Cobalt Blueprint",
        is_dark: false,
        uses_mica: false,
        bg: Color::hex(0xF6F8FB),
        surface: Color::hex(0xFFFFFF),
        fg: Color::hex(0x0F172A),
        muted_fg: Color::hex(0x475569),
        border: Color::hex(0xCBD5E1),
        input_bg: Color::hex(0xFFFFFF),
        hover: Color::hex(0xEBF2FC),
        tab_active: Color::hex(0xFFFFFF),
        accent: Color::hex(0x0047AB),
        accent_soft: Color::rgba(0x00, 0x47, 0xAB, 0x1A),
        accent_border: Color::rgba(0x00, 0x47, 0xAB, 0x70),
        pop_bg: Color::hex(0xFFFFFF),
        pop_border: Color::hex(0xCBD5E1),
        url_radius: 4.0,
        ctrl_radius: 4.0,
        canvas_radius: 0.0,
    },
    ThemeTokens {
        id: ThemeId::SwissNewsprint,
        family: ThemeFamily::SwissEditorial,
        code: "D1c",
        name: "Swiss Warm Newsprint",
        is_dark: false,
        uses_mica: false,
        bg: Color::hex(0xEDE7DC),
        surface: Color::hex(0xF6F2EA),
        fg: Color::hex(0x1F1A17),
        muted_fg: Color::hex(0x574E47),
        border: Color::hex(0xCFC6B8),
        input_bg: Color::hex(0xF6F2EA),
        hover: Color::hex(0xE4DDD0),
        tab_active: Color::hex(0xF6F2EA),
        accent: Color::hex(0x26533B),
        accent_soft: Color::rgba(0x26, 0x53, 0x3B, 0x1F),
        accent_border: Color::rgba(0x26, 0x53, 0x3B, 0x75),
        pop_bg: Color::hex(0xF6F2EA),
        pop_border: Color::hex(0xCFC6B8),
        url_radius: 6.0,
        ctrl_radius: 8.0,
        canvas_radius: 6.0,
    },
    // --- D5 · Sunset Glass family (4 themes, Win11 Mica glass + warm dual glow) ---
    ThemeTokens {
        id: ThemeId::SunsetGlass,
        family: ThemeFamily::SunsetGlass,
        code: "D5",
        name: "Golden-Hour Sunset Glass",
        is_dark: true,
        uses_mica: true,
        bg: Color::hex(0x1E0F18),
        surface: Color::rgba(42, 20, 30, 0xAD),
        fg: Color::hex(0xFFF7ED),
        muted_fg: Color::hex(0xFED7AA),
        border: Color::rgba(255, 224, 198, 0x3D),
        input_bg: Color::rgba(26, 12, 20, 0xCC),
        hover: Color::rgba(255, 224, 198, 0x22),
        tab_active: Color::rgba(249, 115, 22, 0x4D),
        accent: Color::hex(0xF97316),
        accent_soft: Color::rgba(249, 115, 22, 0x38),
        accent_border: Color::rgba(249, 115, 22, 0x8F),
        pop_bg: Color::rgba(30, 15, 24, 0xF2),
        pop_border: Color::rgba(255, 224, 198, 0x3D),
        url_radius: 14.0,
        ctrl_radius: 12.0,
        canvas_radius: 18.0,
    },
    ThemeTokens {
        id: ThemeId::DawnApricotGlass,
        family: ThemeFamily::SunsetGlass,
        code: "D5a",
        name: "Dawn Apricot Light Glass",
        is_dark: false,
        uses_mica: true,
        bg: Color::hex(0xFFF3E8),
        surface: Color::rgba(255, 255, 255, 0xB8),
        fg: Color::hex(0x2D181E),
        muted_fg: Color::hex(0x7C5861),
        border: Color::rgba(124, 88, 97, 0x2E),
        input_bg: Color::rgba(255, 255, 255, 0xD9),
        hover: Color::rgba(234, 88, 12, 0x16),
        tab_active: Color::rgba(255, 255, 255, 0xEC),
        // Exact spec #EA580C paired with deep plum ink accent_fg #1A0C10 (5.34:1 WCAG AA).
        accent: Color::hex(0xEA580C),
        accent_soft: Color::rgba(234, 88, 12, 0x24),
        accent_border: Color::rgba(234, 88, 12, 0x7A),
        pop_bg: Color::rgba(255, 248, 242, 0xF5),
        pop_border: Color::rgba(124, 88, 97, 0x30),
        url_radius: 14.0,
        ctrl_radius: 12.0,
        canvas_radius: 18.0,
    },
    ThemeTokens {
        id: ThemeId::VelvetEspressoGlass,
        family: ThemeFamily::SunsetGlass,
        code: "D5b",
        name: "Velvet Espresso & Copper",
        is_dark: true,
        uses_mica: true,
        bg: Color::hex(0x180F0C),
        surface: Color::rgba(34, 21, 16, 0xC2),
        fg: Color::hex(0xFAF3EB),
        muted_fg: Color::hex(0xBFA691),
        border: Color::rgba(245, 158, 11, 0x3D),
        input_bg: Color::rgba(20, 12, 9, 0xD0),
        hover: Color::rgba(245, 158, 11, 0x1E),
        tab_active: Color::rgba(245, 158, 11, 0x36),
        accent: Color::hex(0xF59E0B),
        accent_soft: Color::rgba(245, 158, 11, 0x30),
        accent_border: Color::rgba(245, 158, 11, 0x85),
        pop_bg: Color::rgba(24, 15, 12, 0xF2),
        pop_border: Color::rgba(245, 158, 11, 0x42),
        url_radius: 999.0,
        ctrl_radius: 10.0,
        canvas_radius: 14.0,
    },
    ThemeTokens {
        id: ThemeId::DuskSplitGlass,
        family: ThemeFamily::SunsetGlass,
        code: "D5c",
        name: "Dusk Violet & Peach Glass",
        is_dark: true,
        uses_mica: true,
        bg: Color::hex(0x180F20),
        surface: Color::rgba(34, 21, 44, 0xBD),
        fg: Color::hex(0xFFF5F0),
        muted_fg: Color::hex(0xE2C8D8),
        border: Color::rgba(255, 225, 215, 0x38),
        input_bg: Color::rgba(20, 12, 28, 0xD0),
        hover: Color::rgba(168, 85, 247, 0x22),
        tab_active: Color::rgba(251, 146, 60, 0x38),
        accent: Color::hex(0xFB923C),
        accent_soft: Color::rgba(251, 146, 60, 0x30),
        accent_border: Color::rgba(251, 146, 60, 0x85),
        pop_bg: Color::rgba(24, 15, 32, 0xF2),
        pop_border: Color::rgba(255, 225, 215, 0x3D),
        url_radius: 10.0,
        ctrl_radius: 10.0,
        canvas_radius: 16.0,
    },
];

pub fn all_themes() -> &'static [ThemeTokens] {
    &ALL_THEMES
}

pub fn themes_in_family(family: ThemeFamily) -> &'static [ThemeTokens] {
    match family {
        ThemeFamily::SwissEditorial => &ALL_THEMES[0..4],
        ThemeFamily::SunsetGlass => &ALL_THEMES[4..8],
    }
}

pub fn theme_by_id(id: ThemeId) -> &'static ThemeTokens {
    let idx = match id {
        ThemeId::SwissInk => 0,
        ThemeId::SwissNocturne => 1,
        ThemeId::SwissBlueprint => 2,
        ThemeId::SwissNewsprint => 3,
        ThemeId::SunsetGlass => 4,
        ThemeId::DawnApricotGlass => 5,
        ThemeId::VelvetEspressoGlass => 6,
        ThemeId::DuskSplitGlass => 7,
    };
    &ALL_THEMES[idx]
}

fn srgb_channel_to_linear(channel: u8) -> f32 {
    let c = channel as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn relative_luminance(color: Color) -> f32 {
    let r = srgb_channel_to_linear(color.r);
    let g = srgb_channel_to_linear(color.g);
    let b = srgb_channel_to_linear(color.b);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Computes the WCAG 2.1 contrast ratio between `fg` and an opaque `bg`.
///
/// Invariant: `bg` must be opaque (`bg.a == 0xFF`). If `fg` is translucent, it is
/// composited over `bg` first via [`Color::opaque_over`]. For Mica themes
/// (`uses_mica == true`), composite `theme.bg` over the worst-case window backdrop
/// before compositing chrome surfaces on top.
pub fn contrast_ratio(fg: Color, bg: Color) -> f32 {
    let eff_fg = fg.opaque_over(bg);
    let l1 = relative_luminance(eff_fg);
    let l2 = relative_luminance(bg);
    let (lighter, darker) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (lighter + 0.05) / (darker + 0.05)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn all_eight_d1_d5_themes_exist_with_unique_ids_and_family_traits() {
        let themes = all_themes();
        assert_eq!(themes.len(), 8);
        let unique_ids: HashSet<ThemeId> = themes.iter().map(|t| t.id).collect();
        assert_eq!(unique_ids.len(), 8);
        assert_eq!(ThemeId::default(), ThemeId::SunsetGlass);

        let swiss = themes_in_family(ThemeFamily::SwissEditorial);
        assert_eq!(swiss.len(), 4);
        for t in swiss {
            assert!(t.is_swiss());
            assert!(!t.uses_mica);
            assert_eq!(t.specular_top().a, 0, "{} must have zero sheen", t.code);
            assert_eq!(t.ambient_glow().a, 0, "{} must have zero ambient glow", t.code);
            assert_eq!(t.secondary_glow().a, 0, "{} must have zero secondary glow", t.code);
        }

        let sunset = themes_in_family(ThemeFamily::SunsetGlass);
        assert_eq!(sunset.len(), 4);
        for t in sunset {
            assert!(!t.is_swiss());
            assert!(t.uses_mica);
            assert!(t.specular_top().a > 0, "{} must have glass specular rim", t.code);
            assert!(t.ambient_glow().a > 0, "{} must have warm ambient glow", t.code);
            assert!(t.secondary_glow().a > 0, "{} must have dual secondary glow", t.code);
        }

        assert_eq!(theme_by_id(ThemeId::SwissInk).code, "D1");
        assert_eq!(theme_by_id(ThemeId::SwissNocturne).code, "D1a");
        assert_eq!(theme_by_id(ThemeId::SwissBlueprint).code, "D1b");
        assert_eq!(theme_by_id(ThemeId::SwissNewsprint).code, "D1c");
        assert_eq!(theme_by_id(ThemeId::SunsetGlass).code, "D5");
        assert_eq!(theme_by_id(ThemeId::DawnApricotGlass).code, "D5a");
        assert_eq!(theme_by_id(ThemeId::VelvetEspressoGlass).code, "D5b");
        assert_eq!(theme_by_id(ThemeId::DuskSplitGlass).code, "D5c");

        assert!(!theme_by_id(ThemeId::SwissInk).is_dark);
        assert!(theme_by_id(ThemeId::SwissNocturne).is_dark);
        assert!(!theme_by_id(ThemeId::SwissBlueprint).is_dark);
        assert!(!theme_by_id(ThemeId::SwissNewsprint).is_dark);
        assert!(theme_by_id(ThemeId::SunsetGlass).is_dark);
        assert!(!theme_by_id(ThemeId::DawnApricotGlass).is_dark);
        assert!(theme_by_id(ThemeId::VelvetEspressoGlass).is_dark);
        assert!(theme_by_id(ThemeId::DuskSplitGlass).is_dark);

        assert_eq!(
            serde_json::to_string(&ThemeId::SunsetGlass).unwrap(),
            "\"sunset-glass\""
        );
        assert_eq!(
            serde_json::to_string(&ThemeId::SwissInk).unwrap(),
            "\"swiss-ink\""
        );
        assert_eq!(
            serde_json::to_string(&ThemeId::DuskSplitGlass).unwrap(),
            "\"dusk-split-glass\""
        );
    }

    #[test]
    fn every_theme_meets_wcag_aa_text_contrast() {
        let backdrops = [Color::hex(0x000000), Color::hex(0xFFFFFF)];
        for t in all_themes() {
            for backdrop in backdrops {
                let base = t.bg.opaque_over(backdrop);
                let surface_eff = t.surface.opaque_over(base);
                let surfaces = [
                    ("bg", base),
                    ("surface", surface_eff),
                    ("input_bg", t.input_bg.opaque_over(base)),
                    ("hover", t.hover.opaque_over(base)),
                    ("tab_active", t.tab_active.opaque_over(base)),
                    ("pop_bg", t.pop_bg.opaque_over(base)),
                    ("accent_soft", t.accent_soft.opaque_over(base)),
                    (
                        "accent_soft_over_surface",
                        t.accent_soft.opaque_over(surface_eff),
                    ),
                ];
                for (layer_name, effective_bg) in surfaces {
                    let fg_ratio = contrast_ratio(t.fg, effective_bg);
                    let muted_ratio = contrast_ratio(t.muted_fg, effective_bg);
                    assert!(
                        fg_ratio >= 4.5,
                        "{} ({}) fg/{} over {} contrast {:.2} < 4.5",
                        t.code,
                        t.name,
                        layer_name,
                        backdrop.to_hex_rgb(),
                        fg_ratio
                    );
                    assert!(
                        muted_ratio >= 4.5,
                        "{} ({}) muted_fg/{} over {} contrast {:.2} < 4.5",
                        t.code,
                        t.name,
                        layer_name,
                        backdrop.to_hex_rgb(),
                        muted_ratio
                    );
                }
            }
        }
    }

    #[test]
    fn every_theme_meets_wcag_aa_accent_fg_contrast() {
        for t in all_themes() {
            let ratio = contrast_ratio(t.accent_fg(), t.accent);
            assert!(
                ratio >= 4.5,
                "{} ({}) accent_fg/accent contrast {:.2} < 4.5",
                t.code,
                t.name,
                ratio
            );
        }
    }

    #[test]
    fn every_theme_meets_wcag_aa_danger_fg_contrast() {
        let backdrops = [Color::hex(0x000000), Color::hex(0xFFFFFF)];
        for t in all_themes() {
            for backdrop in backdrops {
                let base = t.bg.opaque_over(backdrop);
                let pop_bg = t.pop_bg.opaque_over(base);
                let hover_bg = t.hover.opaque_over(pop_bg);
                let input_bg = t.input_bg.opaque_over(base);
                let tab_active = t.tab_active.opaque_over(base);
                for (name, bg) in [
                    ("pop_bg", pop_bg),
                    ("hover_over_pop_bg", hover_bg),
                    ("input_bg", input_bg),
                    ("tab_active", tab_active),
                ] {
                    let ratio = contrast_ratio(t.danger_fg(), bg);
                    assert!(
                        ratio >= 4.5,
                        "{} ({}) danger_fg/{} over {} contrast {:.2} < 4.5",
                        t.code,
                        t.name,
                        name,
                        backdrop.to_hex_rgb(),
                        ratio
                    );
                }
            }
        }
    }

    #[test]
    fn color_helpers_and_theme_id_lookup_and_serde_work() {
        assert_eq!(Color::hex(0x22C55E).to_hex_rgb(), "#22C55E");
        let blended = Color::rgba(0xFF, 0xFF, 0xFF, 0x80).opaque_over(Color::hex(0x000000));
        assert_eq!(blended.a, 0xFF);
        assert!((blended.r as i16 - 128).abs() <= 1);
        for t in all_themes() {
            assert_eq!(theme_by_id(t.id), t);
            let json = serde_json::to_string(&t.id).unwrap();
            let roundtrip: ThemeId = serde_json::from_str(&json).unwrap();
            assert_eq!(roundtrip, t.id);
        }
        assert!(serde_json::from_str::<ThemeId>("\"liquid-glass\"").is_err());
        assert!(serde_json::from_str::<ThemeId>("\"OledCarbon\"").is_err());
    }
}
