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
    /// (such as `FrostedGlass`, `LiquidGlass`, or `AuroraGlass` with `uses_mica == true`)
    /// must paint `bg` first across the window backdrop before layering `surface`,
    /// `input_bg`, `tab_active`, or `pop_bg`.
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ThemeId {
    #[default]
    #[serde(rename = "liquid-glass")]
    LiquidGlass,
    #[serde(rename = "aurora-glass")]
    AuroraGlass,
    OledCarbon,
    MidnightShield,
    FrostedGlass,
    StudioCanvas,
    IndigoEmber,
    GraphiteAmber,
    NordicTeal,
    SwissMono,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemeTokens {
    pub id: ThemeId,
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
    /// Returns a crisp, subtle 1px top-edge specular rim highlight tuned for glass vs solid themes.
    pub fn specular_top(&self) -> Color {
        if !self.is_dark {
            Color::rgba(0xFF, 0xFF, 0xFF, 0xBF)
        } else if self.uses_mica {
            Color::rgba(0xFF, 0xFF, 0xFF, 0x26)
        } else {
            Color::rgba(0xFF, 0xFF, 0xFF, 0x17)
        }
    }

    /// Returns a soft ambient glow color derived from `accent` for atmospheric glass backdrops.
    pub fn ambient_glow(&self) -> Color {
        let alpha = if self.uses_mica {
            if self.is_dark { 0x24 } else { 0x1F }
        } else {
            0x0F
        };
        Color::rgba(self.accent.r, self.accent.g, self.accent.b, alpha)
    }

    /// Returns a secondary atmospheric glow hue harmonious with the theme accent.
    pub fn secondary_glow(&self) -> Color {
        let (r, g, b) = match self.id {
            ThemeId::LiquidGlass => (0x63, 0x66, 0xF1), // refined indigo depth glow
            ThemeId::AuroraGlass => (0x2D, 0xD4, 0xBF), // emerald-teal aurora luminescence
            ThemeId::FrostedGlass => (0x38, 0xBD, 0xF8),
            ThemeId::IndigoEmber => (0x63, 0x66, 0xF1),
            ThemeId::NordicTeal => (0x38, 0xBD, 0xF8),
            _ => (self.accent.r, self.accent.g, self.accent.b),
        };
        let alpha = if self.uses_mica {
            if self.is_dark { 0x16 } else { 0x14 }
        } else {
            0x0A
        };
        Color::rgba(r, g, b, alpha)
    }

    /// Returns high-contrast foreground ink intended for solid `accent` fills (e.g. badges).
    pub fn accent_fg(&self) -> Color {
        match self.id {
            ThemeId::LiquidGlass => Color::hex(0x04131E),
            ThemeId::AuroraGlass => Color::hex(0x0F0A1E),
            _ if self.is_dark => Color::hex(0x0B0F17),
            _ => Color::hex(0xFFFFFF),
        }
    }
}

const ALL_THEMES: [ThemeTokens; 10] = [
    ThemeTokens {
        id: ThemeId::LiquidGlass,
        name: "Liquid Glass",
        is_dark: true,
        uses_mica: true,
        bg: Color::hex(0x0B101B),
        surface: Color::rgba(0xFF, 0xFF, 0xFF, 0x14),
        fg: Color::hex(0xF1F6FF),
        muted_fg: Color::hex(0x9BAEC8),
        border: Color::rgba(0xFF, 0xFF, 0xFF, 0x24),
        input_bg: Color::rgba(0x07, 0x0B, 0x14, 0xC2),
        hover: Color::rgba(0xFF, 0xFF, 0xFF, 0x21),
        tab_active: Color::rgba(0x38, 0xBD, 0xF8, 0x2E),
        accent: Color::hex(0x38BDF8),
        accent_soft: Color::rgba(0x38, 0xBD, 0xF8, 0x2E),
        accent_border: Color::rgba(0x38, 0xBD, 0xF8, 0x70),
        pop_bg: Color::rgba(0x0E, 0x15, 0x23, 0xF2),
        pop_border: Color::rgba(0xFF, 0xFF, 0xFF, 0x29),
        url_radius: 10.0,
        ctrl_radius: 9.0,
        canvas_radius: 10.0,
    },
    ThemeTokens {
        id: ThemeId::AuroraGlass,
        name: "Aurora Glass",
        is_dark: true,
        uses_mica: true,
        bg: Color::hex(0x0D0B1A),
        surface: Color::rgba(0xFF, 0xFF, 0xFF, 0x14),
        fg: Color::hex(0xF4F2FF),
        muted_fg: Color::hex(0xA9A2CC),
        border: Color::rgba(0xD2, 0xC8, 0xFF, 0x29),
        input_bg: Color::rgba(0x0A, 0x08, 0x16, 0xC7),
        hover: Color::rgba(0xFF, 0xFF, 0xFF, 0x24),
        tab_active: Color::rgba(0xA7, 0x8B, 0xFA, 0x33),
        accent: Color::hex(0xA78BFA),
        accent_soft: Color::rgba(0xA7, 0x8B, 0xFA, 0x33),
        accent_border: Color::rgba(0xA7, 0x8B, 0xFA, 0x73),
        pop_bg: Color::rgba(0x14, 0x11, 0x26, 0xF2),
        pop_border: Color::rgba(0xD2, 0xC8, 0xFF, 0x33),
        url_radius: 10.0,
        ctrl_radius: 9.0,
        canvas_radius: 10.0,
    },
    ThemeTokens {
        id: ThemeId::OledCarbon,
        name: "OLED Karbon & Zümrüt",
        is_dark: true,
        uses_mica: false,
        bg: Color::hex(0x020617),
        surface: Color::hex(0x0A0F1D),
        fg: Color::hex(0xF8FAFC),
        muted_fg: Color::hex(0x94A3B8),
        border: Color::hex(0x1E293B),
        input_bg: Color::hex(0x0E1425),
        hover: Color::hex(0x111A2E),
        tab_active: Color::hex(0x151E32),
        accent: Color::hex(0x22C55E),
        accent_soft: Color::rgba(0x22, 0xC5, 0x5E, 0x26),
        accent_border: Color::rgba(0x22, 0xC5, 0x5E, 0x66),
        pop_bg: Color::hex(0x0C1222),
        pop_border: Color::hex(0x1E293B),
        url_radius: 8.0,
        ctrl_radius: 8.0,
        canvas_radius: 8.0,
    },
    ThemeTokens {
        id: ThemeId::MidnightShield,
        name: "Gece Kalkanı (Midnight Navy)",
        is_dark: true,
        uses_mica: false,
        bg: Color::hex(0x0F172A),
        surface: Color::hex(0x131D33),
        fg: Color::hex(0xF8FAFC),
        muted_fg: Color::hex(0x94A3B8),
        border: Color::hex(0x24324B),
        input_bg: Color::hex(0x0B1222),
        hover: Color::hex(0x1A2742),
        tab_active: Color::hex(0x1E293B),
        accent: Color::hex(0x38BDF8),
        accent_soft: Color::rgba(0x38, 0xBD, 0xF8, 0x26),
        accent_border: Color::rgba(0x38, 0xBD, 0xF8, 0x66),
        pop_bg: Color::hex(0x111B30),
        pop_border: Color::hex(0x24324B),
        url_radius: 8.0,
        ctrl_radius: 8.0,
        canvas_radius: 8.0,
    },
    ThemeTokens {
        id: ThemeId::FrostedGlass,
        name: "Buzlu Cam (Mica Glass)",
        is_dark: true,
        uses_mica: true,
        bg: Color::rgba(0x11, 0x18, 0x27, 0xCC),
        surface: Color::rgba(0x18, 0x1F, 0x30, 0xAD),
        fg: Color::hex(0xF8FAFC),
        muted_fg: Color::hex(0xCBD5E1),
        border: Color::rgba(0xFF, 0xFF, 0xFF, 0x29),
        input_bg: Color::rgba(0x0F, 0x17, 0x2A, 0x8C),
        hover: Color::rgba(0xFF, 0xFF, 0xFF, 0x1C),
        tab_active: Color::rgba(0xA7, 0x8B, 0xFA, 0x2E),
        accent: Color::hex(0xA78BFA),
        accent_soft: Color::rgba(0xA7, 0x8B, 0xFA, 0x2B),
        accent_border: Color::rgba(0xA7, 0x8B, 0xFA, 0x70),
        pop_bg: Color::rgba(0x14, 0x1B, 0x2B, 0xEC),
        pop_border: Color::rgba(0xFF, 0xFF, 0xFF, 0x30),
        url_radius: 10.0,
        ctrl_radius: 9.0,
        canvas_radius: 10.0,
    },
    ThemeTokens {
        id: ThemeId::StudioCanvas,
        name: "Stüdyo Kömürü & Mor",
        is_dark: true,
        uses_mica: false,
        bg: Color::hex(0x1C1917),
        surface: Color::hex(0x211E1C),
        fg: Color::hex(0xFAFAF9),
        muted_fg: Color::hex(0xA8A29E),
        border: Color::hex(0x332F2C),
        input_bg: Color::hex(0x171513),
        hover: Color::hex(0x282422),
        tab_active: Color::hex(0x2B2624),
        accent: Color::hex(0xA78BFA),
        accent_soft: Color::rgba(0xA7, 0x8B, 0xFA, 0x26),
        accent_border: Color::rgba(0xA7, 0x8B, 0xFA, 0x66),
        pop_bg: Color::hex(0x201D1B),
        pop_border: Color::hex(0x383330),
        url_radius: 9.0,
        ctrl_radius: 8.0,
        canvas_radius: 8.0,
    },
    ThemeTokens {
        id: ThemeId::IndigoEmber,
        name: "Gece İndigo & Kor",
        is_dark: true,
        uses_mica: false,
        bg: Color::hex(0x0F0F23),
        surface: Color::hex(0x15152C),
        fg: Color::hex(0xF8FAFC),
        muted_fg: Color::hex(0xA5B4FC),
        border: Color::hex(0x282850),
        input_bg: Color::hex(0x0B0B1B),
        hover: Color::hex(0x1D1D3D),
        tab_active: Color::hex(0x232347),
        accent: Color::hex(0xFB923C),
        accent_soft: Color::rgba(0xFB, 0x92, 0x3C, 0x26),
        accent_border: Color::rgba(0xFB, 0x92, 0x3C, 0x66),
        pop_bg: Color::hex(0x14142B),
        pop_border: Color::hex(0x2D2D59),
        url_radius: 8.0,
        ctrl_radius: 8.0,
        canvas_radius: 8.0,
    },
    ThemeTokens {
        id: ThemeId::GraphiteAmber,
        name: "Sıcak Grafit & Kehribar",
        is_dark: true,
        uses_mica: false,
        bg: Color::hex(0x141312),
        surface: Color::hex(0x191816),
        fg: Color::hex(0xF5F2EC),
        muted_fg: Color::hex(0xA8A29E),
        border: Color::hex(0x2E2B27),
        input_bg: Color::hex(0x22201D),
        hover: Color::hex(0x24221F),
        tab_active: Color::hex(0x282521),
        accent: Color::hex(0xFBBF24),
        accent_soft: Color::rgba(0xFB, 0xBF, 0x24, 0x24),
        accent_border: Color::rgba(0xFB, 0xBF, 0x24, 0x66),
        pop_bg: Color::hex(0x1B1917),
        pop_border: Color::hex(0x34302B),
        url_radius: 999.0,
        ctrl_radius: 10.0,
        canvas_radius: 8.0,
    },
    ThemeTokens {
        id: ThemeId::NordicTeal,
        name: "İskandinav Ferahlık",
        is_dark: false,
        uses_mica: false,
        bg: Color::hex(0xF0FDFA),
        surface: Color::hex(0xF7FEFC),
        fg: Color::hex(0x134E4A),
        muted_fg: Color::hex(0x475569),
        border: Color::hex(0x99F6E4),
        input_bg: Color::hex(0xFFFFFF),
        hover: Color::hex(0xE6F7F4),
        tab_active: Color::hex(0xFFFFFF),
        accent: Color::hex(0x0F766E),
        accent_soft: Color::rgba(0x0F, 0x76, 0x6E, 0x1A),
        accent_border: Color::rgba(0x0F, 0x76, 0x6E, 0x59),
        pop_bg: Color::hex(0xFFFFFF),
        pop_border: Color::hex(0x99F6E4),
        url_radius: 9.0,
        ctrl_radius: 8.0,
        canvas_radius: 8.0,
    },
    ThemeTokens {
        id: ThemeId::SwissMono,
        name: "İsviçre Monokrom & Altın",
        is_dark: false,
        uses_mica: false,
        bg: Color::hex(0xFFFFFF),
        surface: Color::hex(0xFAFAFA),
        fg: Color::hex(0x171717),
        muted_fg: Color::hex(0x525252),
        border: Color::hex(0xE5E5E5),
        input_bg: Color::hex(0xFFFFFF),
        hover: Color::hex(0xF2F2F2),
        tab_active: Color::hex(0xFFFFFF),
        accent: Color::hex(0xA16207),
        accent_soft: Color::rgba(0xA1, 0x62, 0x07, 0x1A),
        accent_border: Color::rgba(0xA1, 0x62, 0x07, 0x59),
        pop_bg: Color::hex(0xFFFFFF),
        pop_border: Color::hex(0xD4D4D4),
        url_radius: 5.0,
        ctrl_radius: 5.0,
        canvas_radius: 5.0,
    },
];

pub fn all_themes() -> &'static [ThemeTokens] {
    &ALL_THEMES
}

pub fn theme_by_id(id: ThemeId) -> &'static ThemeTokens {
    let idx = match id {
        ThemeId::LiquidGlass => 0,
        ThemeId::AuroraGlass => 1,
        ThemeId::OledCarbon => 2,
        ThemeId::MidnightShield => 3,
        ThemeId::FrostedGlass => 4,
        ThemeId::StudioCanvas => 5,
        ThemeId::IndigoEmber => 6,
        ThemeId::GraphiteAmber => 7,
        ThemeId::NordicTeal => 8,
        ThemeId::SwissMono => 9,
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
    fn all_ten_themes_exist_with_unique_ids_and_default_is_liquid_glass() {
        let themes = all_themes();
        assert_eq!(themes.len(), 10);
        let unique_ids: HashSet<ThemeId> = themes.iter().map(|t| t.id).collect();
        assert_eq!(unique_ids.len(), 10);
        assert_eq!(ThemeId::default(), ThemeId::LiquidGlass);
        assert!(theme_by_id(ThemeId::LiquidGlass).uses_mica);
        assert_eq!(theme_by_id(ThemeId::LiquidGlass).accent, Color::hex(0x38BDF8));
        assert_eq!(theme_by_id(ThemeId::LiquidGlass).accent_fg(), Color::hex(0x04131E));
        assert!(theme_by_id(ThemeId::AuroraGlass).uses_mica);
        assert_eq!(theme_by_id(ThemeId::AuroraGlass).accent, Color::hex(0xA78BFA));
        assert_eq!(theme_by_id(ThemeId::AuroraGlass).accent_fg(), Color::hex(0x0F0A1E));
        assert_eq!(theme_by_id(ThemeId::OledCarbon).accent, Color::hex(0x22C55E));
        assert_eq!(theme_by_id(ThemeId::SwissMono).ctrl_radius, 5.0);
        assert!(theme_by_id(ThemeId::FrostedGlass).uses_mica);
        assert_eq!(
            serde_json::to_string(&ThemeId::LiquidGlass).unwrap(),
            "\"liquid-glass\""
        );
        assert_eq!(
            serde_json::to_string(&ThemeId::AuroraGlass).unwrap(),
            "\"aurora-glass\""
        );
        assert_eq!(
            theme_by_id(ThemeId::LiquidGlass).specular_top(),
            Color::rgba(0xFF, 0xFF, 0xFF, 0x26)
        );
        assert_eq!(
            theme_by_id(ThemeId::OledCarbon).specular_top(),
            Color::rgba(0xFF, 0xFF, 0xFF, 0x17)
        );
        assert_eq!(
            theme_by_id(ThemeId::NordicTeal).specular_top(),
            Color::rgba(0xFF, 0xFF, 0xFF, 0xBF)
        );
        assert_eq!(theme_by_id(ThemeId::LiquidGlass).ambient_glow().a, 0x24);
    }

    #[test]
    fn every_theme_meets_wcag_aa_text_contrast() {
        let backdrops = [Color::hex(0x000000), Color::hex(0xFFFFFF)];
        for t in all_themes() {
            for backdrop in backdrops {
                let base = t.bg.opaque_over(backdrop);
                let surfaces = [
                    ("surface", t.surface.opaque_over(base)),
                    ("input_bg", t.input_bg.opaque_over(base)),
                    ("tab_active", t.tab_active.opaque_over(base)),
                    ("pop_bg", t.pop_bg.opaque_over(base)),
                ];
                for (layer_name, effective_bg) in surfaces {
                    let fg_ratio = contrast_ratio(t.fg, effective_bg);
                    let muted_ratio = contrast_ratio(t.muted_fg, effective_bg);
                    assert!(
                        fg_ratio >= 4.5,
                        "{} fg/{} over {} contrast {:.2} < 4.5",
                        t.name,
                        layer_name,
                        backdrop.to_hex_rgb(),
                        fg_ratio
                    );
                    assert!(
                        muted_ratio >= 4.5,
                        "{} muted_fg/{} over {} contrast {:.2} < 4.5",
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
                "{} accent_fg/accent contrast {:.2} < 4.5",
                t.name,
                ratio
            );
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
    }
}
