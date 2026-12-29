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
            if self.is_dark { 0x16 } else { 0x12 }
        } else {
            0x0B
        };
        Color::rgba(self.accent.r, self.accent.g, self.accent.b, alpha)
    }

    /// Returns a secondary atmospheric glow hue harmonious with the theme accent.
    pub fn secondary_glow(&self) -> Color {
        let (r, g, b) = match self.id {
            ThemeId::LiquidGlass => (0x38, 0xBD, 0xF8), // crisp glacier sky depth glow
            ThemeId::AuroraGlass => (0x06, 0xB6, 0xD4), // deep fjord cyan pairing with arctic mint
            ThemeId::FrostedGlass => (0x93, 0xC5, 0xFD), // delicate pearl-ice blue
            ThemeId::IndigoEmber => (0x38, 0xBD, 0xF8), // arctic cyan pairing with forge orange
            ThemeId::NordicTeal => (0x0D, 0x94, 0x88), // muted eucalyptus teal
            _ => (self.accent.r, self.accent.g, self.accent.b),
        };
        let alpha = if self.uses_mica {
            if self.is_dark { 0x0E } else { 0x0C }
        } else {
            0x07
        };
        Color::rgba(r, g, b, alpha)
    }

    /// Returns high-contrast foreground ink intended for solid `accent` fills (e.g. badges).
    pub fn accent_fg(&self) -> Color {
        match self.id {
            ThemeId::LiquidGlass => Color::hex(0x090D14),
            ThemeId::AuroraGlass => Color::hex(0x051114),
            ThemeId::IndigoEmber => Color::hex(0x0B0F1D),
            ThemeId::StudioCanvas => Color::hex(0x141113),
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
        bg: Color::hex(0x0D0F14),
        surface: Color::rgba(0xFF, 0xFF, 0xFF, 0x13),
        fg: Color::hex(0xF4F7FB),
        muted_fg: Color::hex(0xA2ACC0),
        border: Color::rgba(0xFF, 0xFF, 0xFF, 0x24),
        input_bg: Color::rgba(0x09, 0x0B, 0x10, 0xC7),
        hover: Color::rgba(0xFF, 0xFF, 0xFF, 0x1F),
        tab_active: Color::rgba(0xFF, 0xFF, 0xFF, 0x1C),
        accent: Color::hex(0x60A5FA),
        accent_soft: Color::rgba(0x60, 0xA5, 0xFA, 0x33),
        accent_border: Color::rgba(0x60, 0xA5, 0xFA, 0x85),
        pop_bg: Color::rgba(0x10, 0x13, 0x1A, 0xF2),
        pop_border: Color::rgba(0xFF, 0xFF, 0xFF, 0x29),
        url_radius: 11.0,
        ctrl_radius: 9.0,
        canvas_radius: 10.0,
    },
    ThemeTokens {
        id: ThemeId::AuroraGlass,
        name: "Kuzey Camı (Aurora)",
        is_dark: true,
        uses_mica: true,
        bg: Color::hex(0x071317),
        surface: Color::rgba(0xFF, 0xFF, 0xFF, 0x13),
        fg: Color::hex(0xECFEFF),
        muted_fg: Color::hex(0x8BB5BE),
        border: Color::rgba(0x94, 0xE2, 0xD5, 0x2E),
        input_bg: Color::rgba(0x05, 0x0F, 0x13, 0xCC),
        hover: Color::rgba(0x94, 0xE2, 0xD5, 0x1F),
        tab_active: Color::rgba(0x2D, 0xD4, 0xBF, 0x2E),
        accent: Color::hex(0x2DD4BF),
        accent_soft: Color::rgba(0x2D, 0xD4, 0xBF, 0x33),
        accent_border: Color::rgba(0x2D, 0xD4, 0xBF, 0x85),
        pop_bg: Color::rgba(0x09, 0x17, 0x1C, 0xF2),
        pop_border: Color::rgba(0x94, 0xE2, 0xD5, 0x38),
        url_radius: 11.0,
        ctrl_radius: 9.0,
        canvas_radius: 10.0,
    },
    ThemeTokens {
        id: ThemeId::OledCarbon,
        name: "Saf Karbon (OLED)",
        is_dark: true,
        uses_mica: false,
        bg: Color::hex(0x060608),
        surface: Color::hex(0x101115),
        fg: Color::hex(0xF4F4F5),
        muted_fg: Color::hex(0x9498A3),
        border: Color::hex(0x22242C),
        input_bg: Color::hex(0x0C0D10),
        hover: Color::hex(0x17181E),
        tab_active: Color::hex(0x1B1D24),
        accent: Color::hex(0x10B981),
        accent_soft: Color::rgba(0x10, 0xB9, 0x81, 0x2E),
        accent_border: Color::rgba(0x10, 0xB9, 0x81, 0x7A),
        pop_bg: Color::hex(0x0E0F13),
        pop_border: Color::hex(0x262832),
        url_radius: 8.0,
        ctrl_radius: 8.0,
        canvas_radius: 8.0,
    },
    ThemeTokens {
        id: ThemeId::MidnightShield,
        name: "Safir Gece (Linear)",
        is_dark: true,
        uses_mica: false,
        bg: Color::hex(0x0E131F),
        surface: Color::hex(0x151C2C),
        fg: Color::hex(0xEDF2F9),
        muted_fg: Color::hex(0x94A3B8),
        border: Color::hex(0x263149),
        input_bg: Color::hex(0x0A0F1A),
        hover: Color::hex(0x1C253A),
        tab_active: Color::hex(0x202B44),
        accent: Color::hex(0x38BDF8),
        accent_soft: Color::rgba(0x38, 0xBD, 0xF8, 0x2E),
        accent_border: Color::rgba(0x38, 0xBD, 0xF8, 0x80),
        pop_bg: Color::hex(0x121826),
        pop_border: Color::hex(0x2A3650),
        url_radius: 8.0,
        ctrl_radius: 8.0,
        canvas_radius: 8.0,
    },
    ThemeTokens {
        id: ThemeId::FrostedGlass,
        name: "Buzul Cam (Açık Cam)",
        is_dark: false,
        uses_mica: true,
        bg: Color::hex(0xEEF2F7),
        surface: Color::rgba(0xFF, 0xFF, 0xFF, 0xCC),
        fg: Color::hex(0x0F172A),
        muted_fg: Color::hex(0x475569),
        border: Color::rgba(0x0F, 0x17, 0x2A, 0x1F),
        input_bg: Color::rgba(0xFF, 0xFF, 0xFF, 0xE6),
        hover: Color::rgba(0x0F, 0x17, 0x2A, 0x0F),
        tab_active: Color::rgba(0xFF, 0xFF, 0xFF, 0xF0),
        accent: Color::hex(0x2563EB),
        accent_soft: Color::rgba(0x25, 0x63, 0xEB, 0x1F),
        accent_border: Color::rgba(0x25, 0x63, 0xEB, 0x61),
        pop_bg: Color::rgba(0xF8, 0xFA, 0xFC, 0xF5),
        pop_border: Color::rgba(0x0F, 0x17, 0x2A, 0x24),
        url_radius: 11.0,
        ctrl_radius: 9.0,
        canvas_radius: 10.0,
    },
    ThemeTokens {
        id: ThemeId::StudioCanvas,
        name: "Gül Kömürü (Velvet Rose)",
        is_dark: true,
        uses_mica: false,
        bg: Color::hex(0x141113),
        surface: Color::hex(0x1D181B),
        fg: Color::hex(0xFAF5F7),
        muted_fg: Color::hex(0xB3A3AB),
        border: Color::hex(0x322A2F),
        input_bg: Color::hex(0x100D0F),
        hover: Color::hex(0x262024),
        tab_active: Color::hex(0x2C2328),
        accent: Color::hex(0xFB7185),
        accent_soft: Color::rgba(0xFB, 0x71, 0x85, 0x2E),
        accent_border: Color::rgba(0xFB, 0x71, 0x85, 0x80),
        pop_bg: Color::hex(0x1A1518),
        pop_border: Color::hex(0x382E34),
        url_radius: 9.0,
        ctrl_radius: 8.0,
        canvas_radius: 8.0,
    },
    ThemeTokens {
        id: ThemeId::IndigoEmber,
        name: "Anvil Kor (Vortex)",
        is_dark: true,
        uses_mica: false,
        bg: Color::hex(0x0B0F1D),
        surface: Color::hex(0x12182B),
        fg: Color::hex(0xF8FAFC),
        muted_fg: Color::hex(0x94A3B8),
        border: Color::hex(0x232D47),
        input_bg: Color::hex(0x080C17),
        hover: Color::hex(0x1A223A),
        tab_active: Color::hex(0x1D2742),
        accent: Color::hex(0xF97316),
        accent_soft: Color::rgba(0xF9, 0x73, 0x16, 0x33),
        accent_border: Color::rgba(0xF9, 0x73, 0x16, 0x85),
        pop_bg: Color::hex(0x101627),
        pop_border: Color::hex(0x283352),
        url_radius: 10.0,
        ctrl_radius: 9.0,
        canvas_radius: 10.0,
    },
    ThemeTokens {
        id: ThemeId::GraphiteAmber,
        name: "Espresso & Altın",
        is_dark: true,
        uses_mica: false,
        bg: Color::hex(0x13100E),
        surface: Color::hex(0x1C1815),
        fg: Color::hex(0xF7F3ED),
        muted_fg: Color::hex(0xAFA59B),
        border: Color::hex(0x302A24),
        input_bg: Color::hex(0x0F0C0B),
        hover: Color::hex(0x25201C),
        tab_active: Color::hex(0x2B241E),
        accent: Color::hex(0xF59E0B),
        accent_soft: Color::rgba(0xF5, 0x9E, 0x0B, 0x2E),
        accent_border: Color::rgba(0xF5, 0x9E, 0x0B, 0x80),
        pop_bg: Color::hex(0x191512),
        pop_border: Color::hex(0x362F28),
        url_radius: 999.0,
        ctrl_radius: 10.0,
        canvas_radius: 8.0,
    },
    ThemeTokens {
        id: ThemeId::NordicTeal,
        name: "İskandinav Kâğıt (Sage)",
        is_dark: false,
        uses_mica: false,
        bg: Color::hex(0xF3F7F5),
        surface: Color::hex(0xFFFFFF),
        fg: Color::hex(0x122922),
        muted_fg: Color::hex(0x4B635B),
        border: Color::hex(0xD4E4DD),
        input_bg: Color::hex(0xFFFFFF),
        hover: Color::hex(0xE7F0EC),
        tab_active: Color::hex(0xFFFFFF),
        accent: Color::hex(0x0F766E),
        accent_soft: Color::rgba(0x0F, 0x76, 0x6E, 0x1F),
        accent_border: Color::rgba(0x0F, 0x76, 0x6E, 0x66),
        pop_bg: Color::hex(0xFFFFFF),
        pop_border: Color::hex(0xCBE0D7),
        url_radius: 9.0,
        ctrl_radius: 8.0,
        canvas_radius: 8.0,
    },
    ThemeTokens {
        id: ThemeId::SwissMono,
        name: "İsviçre Minimal (Monokrom)",
        is_dark: false,
        uses_mica: false,
        bg: Color::hex(0xFAFAFA),
        surface: Color::hex(0xFFFFFF),
        fg: Color::hex(0x09090B),
        muted_fg: Color::hex(0x52525B),
        border: Color::hex(0xE4E4E7),
        input_bg: Color::hex(0xFFFFFF),
        hover: Color::hex(0xF4F4F5),
        tab_active: Color::hex(0xFFFFFF),
        accent: Color::hex(0xA16207),
        accent_soft: Color::rgba(0xA1, 0x62, 0x07, 0x1F),
        accent_border: Color::rgba(0xA1, 0x62, 0x07, 0x66),
        pop_bg: Color::hex(0xFFFFFF),
        pop_border: Color::hex(0xD4D4D8),
        url_radius: 6.0,
        ctrl_radius: 6.0,
        canvas_radius: 6.0,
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
        assert_eq!(theme_by_id(ThemeId::LiquidGlass).accent, Color::hex(0x60A5FA));
        assert_eq!(theme_by_id(ThemeId::LiquidGlass).accent_fg(), Color::hex(0x090D14));
        assert!(theme_by_id(ThemeId::AuroraGlass).uses_mica);
        assert_eq!(theme_by_id(ThemeId::AuroraGlass).accent, Color::hex(0x2DD4BF));
        assert_eq!(theme_by_id(ThemeId::AuroraGlass).accent_fg(), Color::hex(0x051114));
        assert!(!theme_by_id(ThemeId::FrostedGlass).is_dark);
        assert!(theme_by_id(ThemeId::FrostedGlass).uses_mica);
        assert_eq!(theme_by_id(ThemeId::OledCarbon).accent, Color::hex(0x10B981));
        assert_eq!(theme_by_id(ThemeId::IndigoEmber).accent, Color::hex(0xF97316));
        assert_eq!(
            theme_by_id(ThemeId::IndigoEmber).secondary_glow(),
            Color::rgba(0x38, 0xBD, 0xF8, 0x07)
        );
        assert_eq!(theme_by_id(ThemeId::SwissMono).ctrl_radius, 6.0);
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
        assert_eq!(theme_by_id(ThemeId::LiquidGlass).ambient_glow().a, 0x16);
        assert_eq!(theme_by_id(ThemeId::LiquidGlass).secondary_glow().a, 0x0E);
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
