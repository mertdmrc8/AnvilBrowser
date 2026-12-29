use std::cell::RefCell;
use std::path::{Path, PathBuf};

use image::imageops::FilterType;

use crate::config::{SearchEngine, Settings};
use crate::session::{TabId, WorkspaceId};
use crate::storage::{Bookmark, DownloadEntry, HistoryEntry};
use crate::theme::{all_themes, Color, ThemeId, ThemeTokens};
use crate::ui::icons::IconId;
use crate::ui::layout::{scale_px, Rect};
use crate::ui::renderer::{
    copy_rgba_to_bgra, draw_rounded_rect, fill_rect, intersect_rect, to_skia_color, ChromeRenderer,
    TextAlign,
};
use crate::url_input::extract_domain;

pub const HOVER_CARD_WIDTH_LOGICAL: i32 = 248;
pub const HOVER_CARD_HEIGHT_LOGICAL: i32 = 174;
const HOVER_CARD_GAP_LOGICAL: i32 = 8;
const ANCHOR_GAP_LOGICAL: i32 = 4;
const MAX_PREVIEW_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_LIBRARY_ITEMS: usize = 8;
const MAX_AUTOCOMPLETE_ITEMS: usize = 6;
const MAX_NEVER_SLEEP_CHIPS: usize = 4;

thread_local! {
    static POPUP_RENDERER: RefCell<ChromeRenderer> = RefCell::new(ChromeRenderer::new());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryTab {
    Bookmarks,
    History,
    Downloads,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PopupKind {
    ShieldMenu,
    RamMenu,
    MainMenu,
    SettingsDrawer,
    LibraryDrawer(LibraryTab),
    Autocomplete,
    TabContextMenu(TabId),
    FindBar,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PopupAction {
    SelectTheme(ThemeId),
    ToggleAdblockSite(String),
    ToggleAdblockGlobal,
    RefreshAdblockLists,
    CheckForUpdates,
    InstallUpdate,
    SleepAllInactive,
    TogglePinTab(TabId),
    SleepTabNow(TabId),
    OpenTabInSplit(TabId),
    MoveTabWorkspace(TabId, WorkspaceId),
    DuplicateTab(TabId),
    CloseTab(TabId),
    Navigate(String),
    SwitchToTab(TabId),
    OpenLibrary(LibraryTab),
    OpenSettings,
    OpenPrivateWindow,
    OpenDevTools,
    ToggleBookmark,
    RemoveBookmark(String),
    FindQuery { query: String, forward: bool },
    CloseFindBar,
    SetAutoSleepMinutes(u32),
    SetSearchEngine(SearchEngine),
    AddNeverSleepDomain(String),
    RemoveNeverSleepDomain(String),
    Dismiss,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoverPreviewData {
    pub tab_id: TabId,
    pub title: String,
    pub domain: String,
    pub status_label: String,
    pub is_sleeping: bool,
    pub preview_path: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutocompleteEntry {
    pub kind_label: String,
    pub title: String,
    pub url: String,
    pub tab_id: Option<TabId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PopoverData {
    pub is_private: bool,
    pub current_url: String,
    pub current_domain: String,
    pub current_tab_blocked: u32,
    pub total_blocked: u32,
    pub adblock_enabled: bool,
    pub adblock_paused_on_site: bool,
    pub adblock_refresh_status: Option<String>,
    pub adblock_refreshing: bool,
    pub update_status_text: String,
    pub update_available_version: Option<String>,
    pub update_busy: bool,
    pub is_bookmarked: bool,
    pub ram_mb: u64,
    pub active_tab_count: usize,
    pub live_bg_tab_count: usize,
    pub sleeping_tab_count: usize,
    pub settings: Settings,
    pub target_tab_id: Option<TabId>,
    pub target_tab_pinned: bool,
    pub target_tab_can_sleep: bool,
    pub target_tab_is_visible: bool,
    pub target_tab_can_split: bool,
    pub active_workspace_id: WorkspaceId,
    pub workspaces: Vec<(WorkspaceId, String, String)>,
    pub bookmarks: Vec<Bookmark>,
    pub history: Vec<HistoryEntry>,
    pub downloads: Vec<DownloadEntry>,
    pub autocomplete_items: Vec<AutocompleteEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HitRegion {
    rect: Rect,
    action: Option<PopupAction>,
    kind: RegionKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RegionKind {
    ThemeTile {
        theme_id: ThemeId,
        label: &'static str,
        selected: bool,
    },
    PillButton {
        label: String,
        active: bool,
        primary: bool,
        disabled: bool,
    },
    TogglePill {
        on: bool,
    },
    Chip {
        label: String,
        removable: bool,
    },
    MenuRow {
        icon: IconId,
        label: String,
        shortcut: String,
        disabled: bool,
        danger: bool,
    },
    IconButton {
        icon: IconId,
    },
    TabHeader {
        label: String,
        active: bool,
    },
    ListRow {
        icon: IconId,
        title: String,
        subtitle: String,
        badge: Option<String>,
    },
    AutocompleteRow {
        icon: IconId,
        title: String,
        url: String,
        badge: String,
    },
    WorkspaceMoveRow {
        badge: String,
        name: String,
    },
    StaticLabel {
        text: String,
        font_logical: i32,
        bold: bool,
        mono: bool,
        muted: bool,
        align: TextAlign,
    },
    StatBox {
        label: String,
        value: String,
    },
    Divider,
}

fn safe_dpi(dpi_scale: f32) -> f32 {
    if dpi_scale.is_finite() {
        dpi_scale.clamp(1.0, 4.0)
    } else {
        1.0
    }
}

/// Computes the screen-space bounds for the non-activating tab hover preview card.
/// Places a DPI-scaled `248x174` card to the right of `tab_screen_rect` + `8px` gap,
/// flipping horizontally when near the right monitor edge and clamping strictly inside
/// `monitor_bounds` (including negative multi-monitor coordinates).
pub fn compute_hover_preview_rect(
    tab_screen_rect: Rect,
    monitor_bounds: Rect,
    dpi_scale: f32,
) -> Rect {
    let dpi = safe_dpi(dpi_scale);
    let raw_w = scale_px(HOVER_CARD_WIDTH_LOGICAL, dpi);
    let raw_h = scale_px(HOVER_CARD_HEIGHT_LOGICAL, dpi);
    let gap = scale_px(HOVER_CARD_GAP_LOGICAL, dpi);

    if monitor_bounds.is_empty() {
        return Rect::new(tab_screen_rect.right() + gap, tab_screen_rect.y, raw_w, raw_h);
    }

    let card_w = raw_w.min(monitor_bounds.w.max(1));
    let card_h = raw_h.min(monitor_bounds.h.max(1));

    let right_x = tab_screen_rect.right() + gap;
    let pref_x = if right_x + card_w <= monitor_bounds.right() {
        right_x
    } else {
        tab_screen_rect.x - gap - card_w
    };
    let max_x = (monitor_bounds.right() - card_w).max(monitor_bounds.x);
    let x = pref_x.clamp(monitor_bounds.x, max_x);

    let max_y = (monitor_bounds.bottom() - card_h).max(monitor_bounds.y);
    let y = tab_screen_rect.y.clamp(monitor_bounds.y, max_y);

    Rect::new(x, y, card_w, card_h)
}

/// Computes screen-space bounds for an anchored popup, dropping below `anchor_screen_rect`
/// when space permits, flipping above near the bottom edge, and clamping cleanly inside
/// `monitor_bounds`.
pub fn compute_anchored_popup_rect(
    anchor_screen_rect: Rect,
    popup_w: i32,
    popup_h: i32,
    monitor_bounds: Rect,
) -> Rect {
    let raw_w = popup_w.max(1);
    let raw_h = popup_h.max(1);
    let gap = ANCHOR_GAP_LOGICAL;

    if monitor_bounds.is_empty() {
        return Rect::new(
            anchor_screen_rect.x,
            anchor_screen_rect.bottom() + gap,
            raw_w,
            raw_h,
        );
    }

    let w = raw_w.min(monitor_bounds.w.max(1));
    let h = raw_h.min(monitor_bounds.h.max(1));

    let pref_x = if anchor_screen_rect.x + w <= monitor_bounds.right() {
        anchor_screen_rect.x
    } else {
        anchor_screen_rect.right() - w
    };
    let max_x = (monitor_bounds.right() - w).max(monitor_bounds.x);
    let x = pref_x.clamp(monitor_bounds.x, max_x);

    let below_y = anchor_screen_rect.bottom() + gap;
    let above_y = anchor_screen_rect.y - gap - h;
    let pref_y = if below_y + h <= monitor_bounds.bottom() {
        below_y
    } else if above_y >= monitor_bounds.y {
        above_y
    } else {
        below_y
    };
    let max_y = (monitor_bounds.bottom() - h).max(monitor_bounds.y);
    let y = pref_y.clamp(monitor_bounds.y, max_y);

    Rect::new(x, y, w, h)
}

pub fn find_bar_size(dpi_scale: f32) -> (i32, i32) {
    let dpi = safe_dpi(dpi_scale);
    (scale_px(312, dpi), scale_px(40, dpi))
}

pub fn compute_find_bar_edit_rect(bar_w: i32, bar_h: i32, dpi_scale: f32) -> Rect {
    let dpi = safe_dpi(dpi_scale);
    let pad = scale_px(8, dpi);
    let btn_sz = scale_px(24, dpi);
    let btn_gap = scale_px(3, dpi);
    let buttons_w = btn_sz * 3 + btn_gap * 2;
    let right_limit = bar_w - pad - buttons_w - scale_px(6, dpi);
    let w = (right_limit - pad).max(40);
    let h = (bar_h - scale_px(12, dpi)).max(18);
    Rect::new(pad, (bar_h - h) / 2, w, h)
}

pub fn compute_find_bar_buttons(bar_w: i32, bar_h: i32, dpi_scale: f32) -> (Rect, Rect, Rect) {
    let dpi = safe_dpi(dpi_scale);
    let pad = scale_px(8, dpi);
    let btn_sz = scale_px(24, dpi);
    let btn_gap = scale_px(3, dpi);
    let y = (bar_h - btn_sz) / 2;
    let close_x = bar_w - pad - btn_sz;
    let next_x = close_x - btn_gap - btn_sz;
    let prev_x = next_x - btn_gap - btn_sz;
    (
        Rect::new(prev_x, y, btn_sz, btn_sz),
        Rect::new(next_x, y, btn_sz, btn_sz),
        Rect::new(close_x, y, btn_sz, btn_sz),
    )
}

pub fn popover_preferred_size(kind: &PopupKind, data: &PopoverData, dpi_scale: f32) -> (i32, i32) {
    let dpi = safe_dpi(dpi_scale);
    let s = |v: i32| scale_px(v, dpi);
    match kind {
        PopupKind::ShieldMenu => (s(276), s(212)),
        PopupKind::RamMenu => (s(272), s(188)),
        PopupKind::MainMenu => {
            let rows = if data.is_private { 6 } else { 7 };
            (s(256), s(16 + rows * 32 + 18))
        }
        PopupKind::SettingsDrawer => {
            let mut h = 34; // header
            let theme_rows = all_themes().len().div_ceil(2) as i32;
            h += 15 + theme_rows * 36 + (theme_rows - 1).max(0) * 4 + 7; // 10 themes 2x5 grid
            h += 15 + 24 + 7; // search engine
            h += 15 + 24 + 7; // auto sleep
            let chip_rows = data
                .settings
                .never_sleep_domains
                .len()
                .min(MAX_NEVER_SLEEP_CHIPS)
                .div_ceil(2) as i32;
            h += 19 + chip_rows * 24 + 5;
            h += 15 + if data.adblock_refresh_status.is_some() { 46 } else { 28 } + 7;
            h += 15 + 26 + 10; // update section
            (s(356), s(h))
        }
        PopupKind::LibraryDrawer(_) => (s(364), s(386)),
        PopupKind::Autocomplete => {
            let count = data.autocomplete_items.len().min(MAX_AUTOCOMPLETE_ITEMS);
            let h = if count == 0 { 0 } else { 12 + count * 38 };
            (s(380), s(h as i32))
        }
        PopupKind::TabContextMenu(_) => {
            let other_ws = data
                .workspaces
                .iter()
                .filter(|(id, _, _)| *id != data.active_workspace_id)
                .count();
            let ws_section = if other_ws > 0 {
                10 + 18 + other_ws as i32 * 28
            } else {
                0
            };
            (s(236), s(16 + 3 * 30 + ws_section + 10 + 2 * 30 + 8))
        }
        PopupKind::FindBar => find_bar_size(dpi),
    }
}

fn build_popover_regions(
    kind: &PopupKind,
    data: &PopoverData,
    width: i32,
    height: i32,
    dpi_scale: f32,
) -> Vec<HitRegion> {
    let dpi = safe_dpi(dpi_scale);
    let s = |v: i32| scale_px(v, dpi);
    let pad = s(12);
    let inner_w = (width - 2 * pad).max(40);
    let mut regions = Vec::new();

    match kind {
        PopupKind::ShieldMenu => {
            let active = data.adblock_enabled && !data.adblock_paused_on_site;
            let y0 = pad;
            let toggle_w = s(50);
            let toggle_h = s(22);
            regions.push(HitRegion {
                rect: Rect::new(pad, y0, inner_w - toggle_w - s(8), s(24)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "Kalkan ve Gizlilik".to_string(),
                    font_logical: 13,
                    bold: true,
                    mono: false,
                    muted: false,
                    align: TextAlign::Left,
                },
            });
            regions.push(HitRegion {
                rect: Rect::new(pad + inner_w - toggle_w, y0 + s(1), toggle_w, toggle_h),
                action: Some(PopupAction::ToggleAdblockGlobal),
                kind: RegionKind::TogglePill {
                    on: data.adblock_enabled,
                },
            });

            let stat_y = y0 + s(34);
            let gap = s(8);
            let stat_w = (inner_w - gap) / 2;
            regions.push(HitRegion {
                rect: Rect::new(pad, stat_y, stat_w, s(50)),
                action: None,
                kind: RegionKind::StatBox {
                    label: "Bu Sekme".to_string(),
                    value: data.current_tab_blocked.to_string(),
                },
            });
            regions.push(HitRegion {
                rect: Rect::new(pad + stat_w + gap, stat_y, inner_w - stat_w - gap, s(50)),
                action: None,
                kind: RegionKind::StatBox {
                    label: "Toplam Oturum".to_string(),
                    value: data.total_blocked.to_string(),
                },
            });

            let dom_y = stat_y + s(60);
            let domain_label = if data.current_domain.is_empty() {
                "Korumalı sistem sayfası".to_string()
            } else {
                data.current_domain.clone()
            };
            regions.push(HitRegion {
                rect: Rect::new(pad, dom_y, inner_w, s(22)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: domain_label,
                    font_logical: 11,
                    bold: true,
                    mono: true,
                    muted: data.current_domain.is_empty(),
                    align: TextAlign::Left,
                },
            });

            let btn_y = dom_y + s(28);
            let has_domain = !data.current_domain.is_empty();
            let btn_label = if !has_domain {
                "Bu sayfa için site ayarı yok"
            } else if data.adblock_paused_on_site {
                "Bu sitede etkinleştir"
            } else {
                "Bu sitede duraklat"
            };
            regions.push(HitRegion {
                rect: Rect::new(pad, btn_y, inner_w, s(32)),
                action: has_domain
                    .then(|| PopupAction::ToggleAdblockSite(data.current_domain.clone())),
                kind: RegionKind::PillButton {
                    label: btn_label.to_string(),
                    active,
                    primary: has_domain && data.adblock_paused_on_site,
                    disabled: !has_domain,
                },
            });

            let hint_y = btn_y + s(40);
            let status_note = if !data.adblock_enabled {
                "Kalkan genel olarak kapalı."
            } else {
                "Google Auth & Flow koruması aktif."
            };
            regions.push(HitRegion {
                rect: Rect::new(pad, hint_y, inner_w, s(18)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: status_note.to_string(),
                    font_logical: 10,
                    bold: false,
                    mono: false,
                    muted: true,
                    align: TextAlign::Left,
                },
            });
        }

        PopupKind::RamMenu => {
            let y0 = pad;
            regions.push(HitRegion {
                rect: Rect::new(pad, y0, inner_w - s(76), s(24)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "Bellek Yönetimi".to_string(),
                    font_logical: 13,
                    bold: true,
                    mono: false,
                    muted: false,
                    align: TextAlign::Left,
                },
            });
            regions.push(HitRegion {
                rect: Rect::new(pad + inner_w - s(72), y0 + s(1), s(72), s(22)),
                action: None,
                kind: RegionKind::Chip {
                    label: format!("{} MB", data.ram_mb),
                    removable: false,
                },
            });

            let stat_y = y0 + s(34);
            let gap = s(6);
            let col_w = (inner_w - 2 * gap) / 3;
            for (idx, (label, val)) in [
                ("Aktif", data.active_tab_count),
                ("Arka Plan", data.live_bg_tab_count),
                ("Uykuda", data.sleeping_tab_count),
            ]
            .into_iter()
            .enumerate()
            {
                let x = pad + idx as i32 * (col_w + gap);
                regions.push(HitRegion {
                    rect: Rect::new(x, stat_y, col_w, s(50)),
                    action: None,
                    kind: RegionKind::StatBox {
                        label: label.to_string(),
                        value: val.to_string(),
                    },
                });
            }

            let btn_y = stat_y + s(62);
            regions.push(HitRegion {
                rect: Rect::new(pad, btn_y, inner_w, s(34)),
                action: Some(PopupAction::SleepAllInactive),
                kind: RegionKind::PillButton {
                    label: "Tüm Pasif Sekmeleri Uyut".to_string(),
                    active: data.live_bg_tab_count > 0,
                    primary: true,
                    disabled: false,
                },
            });

            regions.push(HitRegion {
                rect: Rect::new(pad, btn_y + s(42), inner_w, s(22)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "Sabitlenen, ses çalan ve korumalı siteler uyutulmaz.".to_string(),
                    font_logical: 10,
                    bold: false,
                    mono: false,
                    muted: true,
                    align: TextAlign::Left,
                },
            });
        }

        PopupKind::MainMenu => {
            let mut y = s(8);
            let row_h = s(32);
            let push_row = |regions: &mut Vec<HitRegion>,
                            y: &mut i32,
                            icon: IconId,
                            label: &str,
                            shortcut: &str,
                            action: PopupAction| {
                regions.push(HitRegion {
                    rect: Rect::new(s(8), *y, width - s(16), row_h),
                    action: Some(action),
                    kind: RegionKind::MenuRow {
                        icon,
                        label: label.to_string(),
                        shortcut: shortcut.to_string(),
                        disabled: false,
                        danger: false,
                    },
                });
                *y += row_h;
            };
            let push_divider = |regions: &mut Vec<HitRegion>, y: &mut i32| {
                regions.push(HitRegion {
                    rect: Rect::new(pad, *y + s(4), inner_w, 1),
                    action: None,
                    kind: RegionKind::Divider,
                });
                *y += s(9);
            };
            push_row(
                &mut regions,
                &mut y,
                IconId::Pin,
                "Yer İmleri",
                "",
                PopupAction::OpenLibrary(LibraryTab::Bookmarks),
            );
            push_row(
                &mut regions,
                &mut y,
                IconId::Reload,
                "Geçmiş",
                "",
                PopupAction::OpenLibrary(LibraryTab::History),
            );
            push_row(
                &mut regions,
                &mut y,
                IconId::Back,
                "İndirmeler",
                "",
                PopupAction::OpenLibrary(LibraryTab::Downloads),
            );

            push_divider(&mut regions, &mut y);

            if !data.is_private {
                let bm_label = if data.is_bookmarked {
                    "Yer İminden Kaldır"
                } else {
                    "Yer İmlerine Ekle"
                };
                push_row(
                    &mut regions,
                    &mut y,
                    IconId::Plus,
                    bm_label,
                    "Ctrl+D",
                    PopupAction::ToggleBookmark,
                );
            }
            push_row(
                &mut regions,
                &mut y,
                IconId::Lock,
                "Yeni Gizli Pencere",
                "Ctrl+Shift+N",
                PopupAction::OpenPrivateWindow,
            );
            push_row(
                &mut regions,
                &mut y,
                IconId::Split,
                "Geliştirici Araçları",
                "F12",
                PopupAction::OpenDevTools,
            );

            push_divider(&mut regions, &mut y);

            push_row(
                &mut regions,
                &mut y,
                IconId::Settings,
                "Ayarlar",
                "",
                PopupAction::OpenSettings,
            );
        }

        PopupKind::SettingsDrawer => {
            let mut y = s(8);
            regions.push(HitRegion {
                rect: Rect::new(pad, y, inner_w - s(28), s(22)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "Ayarlar".to_string(),
                    font_logical: 13,
                    bold: true,
                    mono: false,
                    muted: false,
                    align: TextAlign::Left,
                },
            });
            regions.push(HitRegion {
                rect: Rect::new(pad + inner_w - s(22), y, s(22), s(22)),
                action: Some(PopupAction::Dismiss),
                kind: RegionKind::IconButton {
                    icon: IconId::Close,
                },
            });
            y += s(26);

            // Section 1: all themes in a compact 2-column grid (2x5 for 10 themes).
            regions.push(HitRegion {
                rect: Rect::new(pad, y, inner_w, s(14)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "TEMA".to_string(),
                    font_logical: 9,
                    bold: true,
                    mono: false,
                    muted: true,
                    align: TextAlign::Left,
                },
            });
            y += s(15);
            let gap = s(4);
            let tile_w = (inner_w - gap) / 2;
            let tile_h = s(36);
            for (idx, theme_tok) in all_themes().iter().enumerate() {
                let col = (idx % 2) as i32;
                let row = (idx / 2) as i32;
                let tx = pad + col * (tile_w + gap);
                let ty = y + row * (tile_h + gap);
                regions.push(HitRegion {
                    rect: Rect::new(tx, ty, tile_w, tile_h),
                    action: Some(PopupAction::SelectTheme(theme_tok.id)),
                    kind: RegionKind::ThemeTile {
                        theme_id: theme_tok.id,
                        label: theme_tok.name,
                        selected: theme_tok.id == data.settings.theme,
                    },
                });
            }
            let theme_rows = all_themes().len().div_ceil(2) as i32;
            y += theme_rows * tile_h + (theme_rows - 1).max(0) * gap + s(7);

            // Section 2: Search engine chips.
            regions.push(HitRegion {
                rect: Rect::new(pad, y, inner_w, s(14)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "ARAMA MOTORU".to_string(),
                    font_logical: 9,
                    bold: true,
                    mono: false,
                    muted: true,
                    align: TextAlign::Left,
                },
            });
            y += s(15);
            let engines = [
                SearchEngine::Google,
                SearchEngine::DuckDuckGo,
                SearchEngine::Brave,
                SearchEngine::Bing,
            ];
            let chip_gap = s(5);
            let chip_w = (inner_w - 3 * chip_gap) / 4;
            for (idx, eng) in engines.into_iter().enumerate() {
                let x = pad + idx as i32 * (chip_w + chip_gap);
                regions.push(HitRegion {
                    rect: Rect::new(x, y, chip_w, s(24)),
                    action: Some(PopupAction::SetSearchEngine(eng)),
                    kind: RegionKind::PillButton {
                        label: eng.name().to_string(),
                        active: data.settings.search_engine == eng,
                        primary: false,
                        disabled: false,
                    },
                });
            }
            y += s(31);

            // Section 3: Auto-sleep timeout.
            regions.push(HitRegion {
                rect: Rect::new(pad, y, inner_w, s(14)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "OTOMATİK UYKU".to_string(),
                    font_logical: 9,
                    bold: true,
                    mono: false,
                    muted: true,
                    align: TextAlign::Left,
                },
            });
            y += s(15);
            for (idx, (mins, label)) in [
                (5u32, "5 dk"),
                (10, "10 dk"),
                (30, "30 dk"),
                (0, "Kapalı"),
            ]
            .into_iter()
            .enumerate()
            {
                let x = pad + idx as i32 * (chip_w + chip_gap);
                regions.push(HitRegion {
                    rect: Rect::new(x, y, chip_w, s(24)),
                    action: Some(PopupAction::SetAutoSleepMinutes(mins)),
                    kind: RegionKind::PillButton {
                        label: label.to_string(),
                        active: data.settings.auto_sleep_minutes == mins,
                        primary: false,
                        disabled: false,
                    },
                });
            }
            y += s(31);

            // Section 4: Never-sleep domains.
            let can_protect_current = !data.is_private
                && !data.current_domain.is_empty()
                && !data.settings.never_sleep_domains.contains(&data.current_domain);
            regions.push(HitRegion {
                rect: Rect::new(pad, y, inner_w - s(110), s(14)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "ASLA UYUTMA".to_string(),
                    font_logical: 9,
                    bold: true,
                    mono: false,
                    muted: true,
                    align: TextAlign::Left,
                },
            });
            if can_protect_current {
                regions.push(HitRegion {
                    rect: Rect::new(pad + inner_w - s(104), y - s(2), s(104), s(18)),
                    action: Some(PopupAction::AddNeverSleepDomain(
                        data.current_domain.clone(),
                    )),
                    kind: RegionKind::PillButton {
                        label: "Bu siteyi koru".to_string(),
                        active: true,
                        primary: false,
                        disabled: false,
                    },
                });
            }
            y += s(19);
            let dom_list: Vec<&String> = data
                .settings
                .never_sleep_domains
                .iter()
                .take(MAX_NEVER_SLEEP_CHIPS)
                .collect();
            if !dom_list.is_empty() {
                let d_w = (inner_w - gap) / 2;
                let d_h = s(20);
                for (idx, dom) in dom_list.iter().enumerate() {
                    let col = (idx % 2) as i32;
                    let row = (idx / 2) as i32;
                    let dx = pad + col * (d_w + gap);
                    let dy = y + row * (d_h + s(4));
                    regions.push(HitRegion {
                        rect: Rect::new(dx, dy, d_w, d_h),
                        action: (!data.is_private)
                            .then(|| PopupAction::RemoveNeverSleepDomain((*dom).clone())),
                        kind: RegionKind::Chip {
                            label: (*dom).clone(),
                            removable: !data.is_private,
                        },
                    });
                }
                y += dom_list.len().div_ceil(2) as i32 * s(24) + s(5);
            } else {
                y += s(5);
            }

            // Section 5: Online adblock list refresh (background thread).
            regions.push(HitRegion {
                rect: Rect::new(pad, y, inner_w, s(14)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "REKLAM ENGELLEYİCİ".to_string(),
                    font_logical: 9,
                    bold: true,
                    mono: false,
                    muted: true,
                    align: TextAlign::Left,
                },
            });
            y += s(15);
            let refresh_label = if data.adblock_refreshing {
                "Güncelleniyor..."
            } else {
                "Filtre Listelerini Güncelle"
            };
            regions.push(HitRegion {
                rect: Rect::new(pad, y, inner_w, s(28)),
                action: (!data.adblock_refreshing).then_some(PopupAction::RefreshAdblockLists),
                kind: RegionKind::PillButton {
                    label: refresh_label.to_string(),
                    active: false,
                    primary: true,
                    disabled: data.adblock_refreshing,
                },
            });
            if let Some(ref msg) = data.adblock_refresh_status {
                regions.push(HitRegion {
                    rect: Rect::new(pad, y + s(30), inner_w, s(16)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: msg.clone(),
                        font_logical: 10,
                        bold: false,
                        mono: false,
                        muted: true,
                        align: TextAlign::Left,
                    },
                });
                y += s(46) + s(7);
            } else {
                y += s(28) + s(7);
            }

            // Section 6: GitHub Releases auto-update.
            regions.push(HitRegion {
                rect: Rect::new(pad, y, inner_w, s(14)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: format!("GÜNCELLEME (v{})", crate::updater::CURRENT_VERSION),
                    font_logical: 9,
                    bold: true,
                    mono: false,
                    muted: true,
                    align: TextAlign::Left,
                },
            });
            y += s(15);
            let btn_w = if data.update_available_version.is_some() {
                s(116)
            } else {
                s(92)
            };
            let status_w = (inner_w - btn_w - s(8)).max(60);
            let status_text = if data.update_status_text.is_empty() {
                format!("Sürüm v{}", crate::updater::CURRENT_VERSION)
            } else {
                data.update_status_text.clone()
            };
            regions.push(HitRegion {
                rect: Rect::new(pad, y, status_w, s(26)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: status_text,
                    font_logical: 10,
                    bold: false,
                    mono: false,
                    muted: data.update_available_version.is_none(),
                    align: TextAlign::Left,
                },
            });
            let (btn_label, btn_action, btn_primary) =
                if let Some(ref ver) = data.update_available_version {
                    let lbl = if data.update_busy {
                        "İndiriliyor...".to_string()
                    } else {
                        format!("v{ver} Kur")
                    };
                    (
                        lbl,
                        (!data.update_busy).then_some(PopupAction::InstallUpdate),
                        true,
                    )
                } else {
                    let lbl = if data.update_busy {
                        "Kontrol...".to_string()
                    } else {
                        "Denetle".to_string()
                    };
                    (
                        lbl,
                        (!data.update_busy).then_some(PopupAction::CheckForUpdates),
                        false,
                    )
                };
            regions.push(HitRegion {
                rect: Rect::new(pad + inner_w - btn_w, y, btn_w, s(26)),
                action: btn_action,
                kind: RegionKind::PillButton {
                    label: btn_label,
                    active: data.update_available_version.is_some() && !data.update_busy,
                    primary: btn_primary,
                    disabled: data.update_busy,
                },
            });
        }

        PopupKind::LibraryDrawer(active_tab) => {
            let mut y = s(10);
            let close_sz = s(24);
            let tabs_w = inner_w - close_sz - s(6);
            let tab_gap = s(4);
            let tw = (tabs_w - 2 * tab_gap) / 3;
            for (idx, (tab, label)) in [
                (LibraryTab::Bookmarks, "Yer İmleri"),
                (LibraryTab::History, "Geçmiş"),
                (LibraryTab::Downloads, "İndirmeler"),
            ]
            .into_iter()
            .enumerate()
            {
                let x = pad + idx as i32 * (tw + tab_gap);
                regions.push(HitRegion {
                    rect: Rect::new(x, y, tw, s(26)),
                    action: Some(PopupAction::OpenLibrary(tab)),
                    kind: RegionKind::TabHeader {
                        label: label.to_string(),
                        active: tab == *active_tab,
                    },
                });
            }
            regions.push(HitRegion {
                rect: Rect::new(pad + inner_w - close_sz, y + s(1), close_sz, close_sz),
                action: Some(PopupAction::Dismiss),
                kind: RegionKind::IconButton {
                    icon: IconId::Close,
                },
            });
            y += s(34);

            regions.push(HitRegion {
                rect: Rect::new(pad, y, inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += s(6);

            if data.is_private {
                regions.push(HitRegion {
                    rect: Rect::new(pad, y, inner_w, s(24)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: "Gizli pencerede veriler diske kaydedilmez.".to_string(),
                        font_logical: 10,
                        bold: false,
                        mono: false,
                        muted: true,
                        align: TextAlign::Left,
                    },
                });
                y += s(26);
            }

            let row_h = s(40);
            match active_tab {
                LibraryTab::Bookmarks => {
                    if data.bookmarks.is_empty() {
                        regions.push(HitRegion {
                            rect: Rect::new(pad, y + s(40), inner_w, s(24)),
                            action: None,
                            kind: RegionKind::StaticLabel {
                                text: "Henüz kayıtlı yer imi yok.".to_string(),
                                font_logical: 11,
                                bold: false,
                                mono: false,
                                muted: true,
                                align: TextAlign::Center,
                            },
                        });
                    } else {
                        for bm in data.bookmarks.iter().take(MAX_LIBRARY_ITEMS) {
                            if y + row_h > height - s(6) {
                                break;
                            }
                            let rm_sz = s(22);
                            let subtitle = extract_domain(&bm.url).unwrap_or_else(|| bm.url.clone());
                            regions.push(HitRegion {
                                rect: Rect::new(s(8), y, width - s(16) - rm_sz - s(4), row_h),
                                action: Some(PopupAction::Navigate(bm.url.clone())),
                                kind: RegionKind::ListRow {
                                    icon: IconId::Pin,
                                    title: if bm.title.is_empty() {
                                        subtitle.clone()
                                    } else {
                                        bm.title.clone()
                                    },
                                    subtitle,
                                    badge: None,
                                },
                            });
                            regions.push(HitRegion {
                                rect: Rect::new(
                                    width - s(8) - rm_sz,
                                    y + (row_h - rm_sz) / 2,
                                    rm_sz,
                                    rm_sz,
                                ),
                                action: Some(PopupAction::RemoveBookmark(bm.url.clone())),
                                kind: RegionKind::IconButton {
                                    icon: IconId::Close,
                                },
                            });
                            y += row_h;
                        }
                    }
                }
                LibraryTab::History => {
                    if data.history.is_empty() {
                        regions.push(HitRegion {
                            rect: Rect::new(pad, y + s(40), inner_w, s(24)),
                            action: None,
                            kind: RegionKind::StaticLabel {
                                text: "Geçmiş boş.".to_string(),
                                font_logical: 11,
                                bold: false,
                                mono: false,
                                muted: true,
                                align: TextAlign::Center,
                            },
                        });
                    } else {
                        for item in data.history.iter().take(MAX_LIBRARY_ITEMS) {
                            if y + row_h > height - s(6) {
                                break;
                            }
                            let subtitle =
                                extract_domain(&item.url).unwrap_or_else(|| item.url.clone());
                            regions.push(HitRegion {
                                rect: Rect::new(s(8), y, width - s(16), row_h),
                                action: Some(PopupAction::Navigate(item.url.clone())),
                                kind: RegionKind::ListRow {
                                    icon: IconId::Globe,
                                    title: if item.title.is_empty() {
                                        subtitle.clone()
                                    } else {
                                        item.title.clone()
                                    },
                                    subtitle,
                                    badge: (item.visit_count > 1)
                                        .then(|| format!("×{}", item.visit_count)),
                                },
                            });
                            y += row_h;
                        }
                    }
                }
                LibraryTab::Downloads => {
                    if data.downloads.is_empty() {
                        regions.push(HitRegion {
                            rect: Rect::new(pad, y + s(40), inner_w, s(24)),
                            action: None,
                            kind: RegionKind::StaticLabel {
                                text: "Henüz indirme yok.".to_string(),
                                font_logical: 11,
                                bold: false,
                                mono: false,
                                muted: true,
                                align: TextAlign::Center,
                            },
                        });
                    } else {
                        for dl in data.downloads.iter().take(MAX_LIBRARY_ITEMS) {
                            if y + row_h > height - s(6) {
                                break;
                            }
                            let status_tr = match dl.status.as_str() {
                                "in_progress" => "İndiriliyor",
                                "completed" => "Tamamlandı",
                                "interrupted" => "Kesildi",
                                other => other,
                            };
                            regions.push(HitRegion {
                                rect: Rect::new(s(8), y, width - s(16), row_h),
                                action: None,
                                kind: RegionKind::ListRow {
                                    icon: IconId::Back,
                                    title: dl.filename.clone(),
                                    subtitle: dl.dest_path.clone(),
                                    badge: Some(status_tr.to_string()),
                                },
                            });
                            y += row_h;
                        }
                    }
                }
            }
        }

        PopupKind::Autocomplete => {
            let mut y = s(6);
            let row_h = s(38);
            for item in data.autocomplete_items.iter().take(MAX_AUTOCOMPLETE_ITEMS) {
                let action = match item.tab_id {
                    Some(tid) => PopupAction::SwitchToTab(tid),
                    None => PopupAction::Navigate(item.url.clone()),
                };
                let icon = if item.tab_id.is_some() {
                    IconId::Split
                } else if item.url.starts_with("https://") {
                    IconId::Lock
                } else {
                    IconId::Globe
                };
                regions.push(HitRegion {
                    rect: Rect::new(s(6), y, width - s(12), row_h),
                    action: Some(action),
                    kind: RegionKind::AutocompleteRow {
                        icon,
                        title: if item.title.is_empty() {
                            item.url.clone()
                        } else {
                            item.title.clone()
                        },
                        url: item.url.clone(),
                        badge: item.kind_label.clone(),
                    },
                });
                y += row_h;
            }
        }

        PopupKind::TabContextMenu(tab_id) => {
            let tid = *tab_id;
            let mut y = s(8);
            let row_h = s(30);
            let pin_label = if data.target_tab_pinned {
                "Korumayı Kaldır"
            } else {
                "Sabitle"
            };
            regions.push(HitRegion {
                rect: Rect::new(s(6), y, width - s(12), row_h),
                action: Some(PopupAction::TogglePinTab(tid)),
                kind: RegionKind::MenuRow {
                    icon: IconId::Pin,
                    label: pin_label.to_string(),
                    shortcut: String::new(),
                    disabled: false,
                    danger: false,
                },
            });
            y += row_h;

            regions.push(HitRegion {
                rect: Rect::new(s(6), y, width - s(12), row_h),
                action: data
                    .target_tab_can_sleep
                    .then_some(PopupAction::SleepTabNow(tid)),
                kind: RegionKind::MenuRow {
                    icon: IconId::Sleep,
                    label: "Şimdi Uyut".to_string(),
                    shortcut: String::new(),
                    disabled: !data.target_tab_can_sleep,
                    danger: false,
                },
            });
            y += row_h;

            regions.push(HitRegion {
                rect: Rect::new(s(6), y, width - s(12), row_h),
                action: data
                    .target_tab_can_split
                    .then_some(PopupAction::OpenTabInSplit(tid)),
                kind: RegionKind::MenuRow {
                    icon: IconId::Split,
                    label: "Yan Yana Aç".to_string(),
                    shortcut: String::new(),
                    disabled: !data.target_tab_can_split,
                    danger: false,
                },
            });
            y += row_h;

            let others: Vec<&(WorkspaceId, String, String)> = data
                .workspaces
                .iter()
                .filter(|(id, _, _)| *id != data.active_workspace_id)
                .collect();
            if !others.is_empty() {
                regions.push(HitRegion {
                    rect: Rect::new(pad, y + s(4), inner_w, 1),
                    action: None,
                    kind: RegionKind::Divider,
                });
                y += s(10);
                regions.push(HitRegion {
                    rect: Rect::new(pad, y, inner_w, s(16)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: "ÇALIŞMA ALANINA TAŞI".to_string(),
                        font_logical: 9,
                        bold: true,
                        mono: false,
                        muted: true,
                        align: TextAlign::Left,
                    },
                });
                y += s(18);
                for (ws_id, ws_name, ws_badge) in others {
                    regions.push(HitRegion {
                        rect: Rect::new(s(6), y, width - s(12), s(28)),
                        action: Some(PopupAction::MoveTabWorkspace(tid, *ws_id)),
                        kind: RegionKind::WorkspaceMoveRow {
                            badge: ws_badge.clone(),
                            name: ws_name.clone(),
                        },
                    });
                    y += s(28);
                }
            }

            regions.push(HitRegion {
                rect: Rect::new(pad, y + s(4), inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += s(10);

            regions.push(HitRegion {
                rect: Rect::new(s(6), y, width - s(12), row_h),
                action: Some(PopupAction::DuplicateTab(tid)),
                kind: RegionKind::MenuRow {
                    icon: IconId::Plus,
                    label: "Çoğalt".to_string(),
                    shortcut: String::new(),
                    disabled: false,
                    danger: false,
                },
            });
            y += row_h;

            regions.push(HitRegion {
                rect: Rect::new(s(6), y, width - s(12), row_h),
                action: Some(PopupAction::CloseTab(tid)),
                kind: RegionKind::MenuRow {
                    icon: IconId::Close,
                    label: "Kapat".to_string(),
                    shortcut: "Ctrl+W".to_string(),
                    disabled: false,
                    danger: true,
                },
            });
        }

        PopupKind::FindBar => {}
    }

    regions
}

fn hit_test_region_index(
    kind: &PopupKind,
    data: &PopoverData,
    width: i32,
    height: i32,
    dpi_scale: f32,
    x: i32,
    y: i32,
) -> Option<usize> {
    let regions = build_popover_regions(kind, data, width, height, dpi_scale);
    regions
        .iter()
        .enumerate()
        .rev()
        .find(|(_, r)| r.action.is_some() && r.rect.contains(x, y))
        .map(|(idx, _)| idx)
}

pub(crate) fn hit_test_popover(
    kind: &PopupKind,
    data: &PopoverData,
    width: i32,
    height: i32,
    dpi_scale: f32,
    x: i32,
    y: i32,
) -> Option<PopupAction> {
    let regions = build_popover_regions(kind, data, width, height, dpi_scale);
    regions
        .into_iter()
        .rev()
        .find(|r| r.action.is_some() && r.rect.contains(x, y))
        .and_then(|r| r.action)
}

/// Renders the non-activating tab hover preview card into an opaque top-down BGRA buffer.
pub fn render_hover_preview_card(
    data: &HoverPreviewData,
    theme: &ThemeTokens,
    dpi_scale: f32,
    width: u32,
    height: u32,
) -> Vec<u8> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let Some(byte_len) = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
    else {
        return Vec::new();
    };
    let Some(mut pixmap) = tiny_skia::Pixmap::new(width, height) else {
        return Vec::new();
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
    let mut pm = pixmap.as_mut();
    pm.fill(to_skia_color(pop_bg));
    draw_rounded_rect(&mut pm, full, 10.0 * dpi, Some(pop_bg), Some((pop_border, 1.0)));

    let pad = scale_px(8, dpi);
    let thumb_h = (height as i32 - scale_px(56, dpi)).max(24);
    let thumb_rect = Rect::new(pad, pad, (width as i32 - 2 * pad).max(1), thumb_h);

    let thumb_loaded = data
        .preview_path
        .as_deref()
        .and_then(|path| load_preview_pixmap(path, thumb_rect.w as u32, thumb_rect.h as u32));

    POPUP_RENDERER.with(|cell| {
        let mut renderer = cell.borrow_mut();

        if let Some(img_pm) = thumb_loaded {
            draw_rounded_pixmap(&mut pm, &img_pm, thumb_rect, 6.0 * dpi);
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
            renderer.draw_icon(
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
        renderer.draw_text_line(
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
        renderer.draw_text_line(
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
        renderer.draw_text_line(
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
    });

    let mut out = vec![0u8; byte_len];
    copy_rgba_to_bgra(pixmap.data(), &mut out);
    out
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
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let Some(byte_len) = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
    else {
        return Vec::new();
    };
    let Some(mut pixmap) = tiny_skia::Pixmap::new(width, height) else {
        return Vec::new();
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
    let danger_red = Color::hex(0xEF4444);

    let full = Rect::new(0, 0, width as i32, height as i32);
    let mut pm = pixmap.as_mut();
    pm.fill(to_skia_color(pop_bg));
    draw_rounded_rect(&mut pm, full, 8.0 * dpi, Some(pop_bg), Some((pop_border, 1.0)));

    let regions = build_popover_regions(kind, data, width as i32, height as i32, dpi);
    let ctrl_r = (theme.ctrl_radius * dpi).min(8.0 * dpi);

    POPUP_RENDERER.with(|cell| {
        let mut renderer = cell.borrow_mut();

        for (idx, reg) in regions.iter().enumerate() {
            let hovered = hovered_idx == Some(idx) && reg.action.is_some();
            let r = reg.rect;
            match &reg.kind {
                RegionKind::Divider => {
                    fill_rect(&mut pm, r, pop_border);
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
                        &mut pm,
                        text,
                        r,
                        *font_logical as f32 * dpi,
                        fg,
                        *mono,
                        *bold,
                        *align,
                        r,
                    );
                }
                RegionKind::StatBox { label, value } => {
                    draw_rounded_rect(&mut pm, r, ctrl_r, Some(input_bg), Some((pop_border, 1.0)));
                    let val_r = Rect::new(r.x + scale_px(6, dpi), r.y + scale_px(5, dpi), r.w - scale_px(12, dpi), scale_px(22, dpi));
                    let lbl_r = Rect::new(r.x + scale_px(6, dpi), val_r.bottom(), r.w - scale_px(12, dpi), scale_px(16, dpi));
                    renderer.draw_text_line(&mut pm, value, val_r, 15.0 * dpi, theme.fg, true, true, TextAlign::Center, val_r);
                    renderer.draw_text_line(&mut pm, label, lbl_r, 9.5 * dpi, theme.muted_fg, false, false, TextAlign::Center, lbl_r);
                }
                RegionKind::TogglePill { on } => {
                    let pill_bg = if *on { theme.accent } else { input_bg };
                    let border = if *on { theme.accent } else { pop_border };
                    draw_rounded_rect(&mut pm, r, r.h as f32 * 0.5, Some(pill_bg), Some((border, 1.0)));
                    let knob_d = (r.h - scale_px(6, dpi)).max(8);
                    let knob_x = if *on {
                        r.right() - scale_px(3, dpi) - knob_d
                    } else {
                        r.x + scale_px(3, dpi)
                    };
                    let knob_r = Rect::new(knob_x, r.y + (r.h - knob_d) / 2, knob_d, knob_d);
                    let knob_color = if *on { Color::hex(0xFFFFFF) } else { theme.muted_fg };
                    draw_rounded_rect(&mut pm, knob_r, knob_d as f32 * 0.5, Some(knob_color), None);
                }
                RegionKind::PillButton {
                    label,
                    active,
                    primary,
                    disabled,
                } => {
                    let (bg, border, fg) = if *disabled {
                        (input_bg, pop_border, theme.muted_fg)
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
                    draw_rounded_rect(&mut pm, r, ctrl_r, Some(bg), Some((border, 1.0)));
                    renderer.draw_text_line(
                        &mut pm,
                        label,
                        Rect::new(r.x + scale_px(4, dpi), r.y, (r.w - scale_px(8, dpi)).max(1), r.h),
                        10.5 * dpi,
                        fg,
                        false,
                        *active || *primary,
                        TextAlign::Center,
                        r,
                    );
                }
                RegionKind::Chip { label, removable } => {
                    let bg = if hovered { hover_bg } else { input_bg };
                    let border = if hovered { accent_border } else { pop_border };
                    draw_rounded_rect(&mut pm, r, r.h as f32 * 0.5, Some(bg), Some((border, 1.0)));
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
                        renderer.draw_text_line(&mut pm, label, tx_r, 9.8 * dpi, theme.fg, true, false, TextAlign::Left, tx_r);
                        renderer.draw_icon(&mut pm, IconId::Close, icon_sz, theme.muted_fg, ix, iy, r, 1.0);
                    } else {
                        renderer.draw_text_line(&mut pm, label, r, 10.0 * dpi, theme.fg, true, true, TextAlign::Center, r);
                    }
                }
                RegionKind::ThemeTile {
                    theme_id,
                    label,
                    selected,
                } => {
                    let tok = crate::theme::theme_by_id(*theme_id);
                    let tile_bg = if hovered { hover_bg } else { input_bg };
                    let border = if *selected {
                        (theme.accent, 1.5 * dpi)
                    } else if hovered {
                        (accent_border, 1.0)
                    } else {
                        (pop_border, 1.0)
                    };
                    draw_rounded_rect(&mut pm, r, ctrl_r, Some(tile_bg), Some(border));

                    // 4-color swatch bar.
                    let sw_pad = scale_px(7, dpi);
                    let sw_h = scale_px(10, dpi);
                    let sw_w = scale_px(18, dpi);
                    let sw_gap = scale_px(2, dpi);
                    let sw_fb = if tok.is_dark { Color::hex(0x000000) } else { Color::hex(0xFFFFFF) };
                    let t_bg = tok.bg.opaque_over(sw_fb);
                    let swatches = [
                        t_bg,
                        tok.surface.opaque_over(t_bg),
                        tok.accent,
                        tok.fg,
                    ];
                    for (si, sw_c) in swatches.into_iter().enumerate() {
                        let sr = Rect::new(
                            r.x + sw_pad + si as i32 * (sw_w + sw_gap),
                            r.y + scale_px(5, dpi),
                            sw_w,
                            sw_h,
                        );
                        draw_rounded_rect(&mut pm, sr, 2.5 * dpi, Some(sw_c), Some((pop_border, 0.75)));
                    }

                    if *selected {
                        draw_checkmark(
                            &mut pm,
                            r.right() - scale_px(14, dpi),
                            r.y + scale_px(10, dpi),
                            scale_px(9, dpi) as f32,
                            theme.accent,
                        );
                    }

                    let name_r = Rect::new(
                        r.x + sw_pad,
                        r.y + scale_px(18, dpi),
                        (r.w - 2 * sw_pad).max(1),
                        scale_px(15, dpi),
                    );
                    renderer.draw_text_line(
                        &mut pm,
                        label,
                        name_r,
                        9.8 * dpi,
                        if *selected { theme.fg } else { theme.muted_fg },
                        false,
                        *selected,
                        TextAlign::Left,
                        name_r,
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
                    draw_rounded_rect(&mut pm, r, ctrl_r, Some(bg), Some((border, 1.0)));
                    renderer.draw_text_line(&mut pm, label, r, 10.5 * dpi, fg, false, *active, TextAlign::Center, r);
                }
                RegionKind::IconButton { icon } => {
                    if hovered {
                        draw_rounded_rect(&mut pm, r, 5.0 * dpi, Some(hover_bg), None);
                    }
                    let icon_sz = scale_px(13, dpi).max(10) as u32;
                    let ix = r.x + (r.w - icon_sz as i32) / 2;
                    let iy = r.y + (r.h - icon_sz as i32) / 2;
                    let tint = if hovered { theme.fg } else { theme.muted_fg };
                    renderer.draw_icon(&mut pm, *icon, icon_sz, tint, ix, iy, r, 1.0);
                }
                RegionKind::MenuRow {
                    icon,
                    label,
                    shortcut,
                    disabled,
                    danger,
                } => {
                    if hovered && !*disabled {
                        draw_rounded_rect(&mut pm, r, 6.0 * dpi, Some(hover_bg), None);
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
                    renderer.draw_icon(&mut pm, *icon, icon_sz, icon_tint, ix, iy, r, op);

                    let sc_w = if shortcut.is_empty() {
                        0
                    } else {
                        scale_px(76, dpi)
                    };
                    let lbl_x = ix + icon_sz as i32 + scale_px(8, dpi);
                    let lbl_r = Rect::new(lbl_x, r.y, (r.right() - scale_px(8, dpi) - sc_w - lbl_x).max(1), r.h);
                    renderer.draw_text_line(&mut pm, label, lbl_r, 11.2 * dpi, fg, false, false, TextAlign::Left, lbl_r);
                    if !shortcut.is_empty() {
                        let sc_r = Rect::new(r.right() - scale_px(8, dpi) - sc_w, r.y, sc_w, r.h);
                        renderer.draw_text_line(&mut pm, shortcut, sc_r, 9.5 * dpi, theme.muted_fg, true, false, TextAlign::Right, sc_r);
                    }
                }
                RegionKind::WorkspaceMoveRow { badge, name } => {
                    if hovered {
                        draw_rounded_rect(&mut pm, r, 6.0 * dpi, Some(hover_bg), None);
                    }
                    let b_w = scale_px(24, dpi);
                    let b_h = scale_px(18, dpi);
                    let b_r = Rect::new(r.x + scale_px(8, dpi), r.y + (r.h - b_h) / 2, b_w, b_h);
                    draw_rounded_rect(&mut pm, b_r, 4.0 * dpi, Some(input_bg), Some((pop_border, 1.0)));
                    renderer.draw_text_line(&mut pm, badge, b_r, 8.8 * dpi, theme.muted_fg, true, true, TextAlign::Center, b_r);
                    let tx_x = b_r.right() + scale_px(8, dpi);
                    let tx_r = Rect::new(tx_x, r.y, (r.right() - scale_px(8, dpi) - tx_x).max(1), r.h);
                    renderer.draw_text_line(&mut pm, name, tx_r, 11.0 * dpi, theme.fg, false, false, TextAlign::Left, tx_r);
                }
                RegionKind::ListRow {
                    icon,
                    title,
                    subtitle,
                    badge,
                } => {
                    if hovered {
                        draw_rounded_rect(&mut pm, r, 6.0 * dpi, Some(hover_bg), None);
                    }
                    let icon_sz = scale_px(14, dpi).max(10) as u32;
                    let ix = r.x + scale_px(8, dpi);
                    let iy = r.y + (r.h - icon_sz as i32) / 2;
                    renderer.draw_icon(&mut pm, *icon, icon_sz, theme.muted_fg, ix, iy, r, 1.0);

                    let badge_w = if badge.is_some() { scale_px(72, dpi) } else { 0 };
                    let tx_x = ix + icon_sz as i32 + scale_px(8, dpi);
                    let tx_w = (r.right() - scale_px(8, dpi) - badge_w - tx_x).max(1);
                    let top_r = Rect::new(tx_x, r.y + scale_px(4, dpi), tx_w, scale_px(17, dpi));
                    let sub_r = Rect::new(tx_x, top_r.bottom(), tx_w, scale_px(15, dpi));
                    renderer.draw_text_line(&mut pm, title, top_r, 11.0 * dpi, theme.fg, false, true, TextAlign::Left, top_r);
                    renderer.draw_text_line(&mut pm, subtitle, sub_r, 9.5 * dpi, theme.muted_fg, true, false, TextAlign::Left, sub_r);
                    if let Some(b_text) = badge {
                        let br = Rect::new(r.right() - scale_px(8, dpi) - badge_w, r.y + scale_px(11, dpi), badge_w, scale_px(18, dpi));
                        draw_rounded_rect(&mut pm, br, 9.0 * dpi, Some(input_bg), Some((pop_border, 1.0)));
                        renderer.draw_text_line(&mut pm, b_text, br, 8.8 * dpi, theme.muted_fg, false, false, TextAlign::Center, br);
                    }
                }
                RegionKind::AutocompleteRow {
                    icon,
                    title,
                    url,
                    badge,
                } => {
                    if hovered {
                        draw_rounded_rect(&mut pm, r, 6.0 * dpi, Some(hover_bg), None);
                    }
                    let icon_sz = scale_px(13, dpi).max(10) as u32;
                    let ix = r.x + scale_px(8, dpi);
                    let iy = r.y + (r.h - icon_sz as i32) / 2;
                    renderer.draw_icon(&mut pm, *icon, icon_sz, theme.accent, ix, iy, r, 1.0);

                    let badge_w = scale_px(56, dpi);
                    let tx_x = ix + icon_sz as i32 + scale_px(8, dpi);
                    let tx_w = (r.right() - scale_px(8, dpi) - badge_w - tx_x).max(1);
                    let top_r = Rect::new(tx_x, r.y + scale_px(3, dpi), tx_w, scale_px(17, dpi));
                    let sub_r = Rect::new(tx_x, top_r.bottom(), tx_w, scale_px(15, dpi));
                    renderer.draw_text_line(&mut pm, title, top_r, 11.0 * dpi, theme.fg, false, true, TextAlign::Left, top_r);
                    renderer.draw_text_line(&mut pm, url, sub_r, 9.2 * dpi, theme.muted_fg, true, false, TextAlign::Left, sub_r);

                    let br = Rect::new(r.right() - scale_px(6, dpi) - badge_w, r.y + scale_px(10, dpi), badge_w, scale_px(18, dpi));
                    draw_rounded_rect(&mut pm, br, 9.0 * dpi, Some(input_bg), Some((pop_border, 1.0)));
                    renderer.draw_text_line(&mut pm, badge, br, 8.8 * dpi, theme.muted_fg, false, false, TextAlign::Center, br);
                }
            }
        }
    });

    let mut out = vec![0u8; byte_len];
    copy_rgba_to_bgra(pixmap.data(), &mut out);
    out
}

/// Renders the Find-in-Page popup background and prev/next/close SVG icon buttons.
pub fn render_find_bar_bgra(
    theme: &ThemeTokens,
    dpi_scale: f32,
    width: u32,
    height: u32,
    hovered_btn: Option<usize>,
) -> Vec<u8> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let Some(byte_len) = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
    else {
        return Vec::new();
    };
    let Some(mut pixmap) = tiny_skia::Pixmap::new(width, height) else {
        return Vec::new();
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

    let full = Rect::new(0, 0, width as i32, height as i32);
    let mut pm = pixmap.as_mut();
    pm.fill(to_skia_color(pop_bg));
    draw_rounded_rect(&mut pm, full, 8.0 * dpi, Some(pop_bg), Some((pop_border, 1.0)));

    let edit_r = compute_find_bar_edit_rect(width as i32, height as i32, dpi);
    let edit_outer = Rect::new(
        edit_r.x - scale_px(3, dpi),
        edit_r.y - scale_px(2, dpi),
        edit_r.w + scale_px(6, dpi),
        edit_r.h + scale_px(4, dpi),
    );
    draw_rounded_rect(
        &mut pm,
        edit_outer,
        5.0 * dpi,
        Some(input_bg),
        Some((pop_border, 1.0)),
    );

    let (prev_r, next_r, close_r) = compute_find_bar_buttons(width as i32, height as i32, dpi);
    let icon_sz = scale_px(13, dpi).max(10) as u32;
    POPUP_RENDERER.with(|cell| {
        let mut renderer = cell.borrow_mut();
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
            renderer.draw_icon(&mut pm, icon, icon_sz, tint, ix, iy, rect, 1.0);
        }
    });

    let mut out = vec![0u8; byte_len];
    copy_rgba_to_bgra(pixmap.data(), &mut out);
    out
}

fn draw_checkmark(pm: &mut tiny_skia::PixmapMut<'_>, cx: i32, cy: i32, size: f32, color: Color) {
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
const MAX_PREVIEW_CACHE_ENTRIES: usize = 16;

thread_local! {
    static PREVIEW_CACHE: RefCell<Vec<(PreviewCacheKey, tiny_skia::Pixmap)>> =
        const { RefCell::new(Vec::new()) };
}

fn load_preview_pixmap(path: &Path, dst_w: u32, dst_h: u32) -> Option<tiny_skia::Pixmap> {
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

    if let Some(cached) = PREVIEW_CACHE.with(|cell| {
        cell.borrow()
            .iter()
            .find(|(k, _)| k == &cache_key)
            .map(|(_, pm)| pm.clone())
    }) {
        return Some(cached);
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

    PREVIEW_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.len() >= MAX_PREVIEW_CACHE_ENTRIES {
            cache.remove(0);
        }
        cache.push((cache_key, pm.clone()));
    });
    Some(pm)
}

fn draw_rounded_pixmap(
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

// =========================================================================
// Win32 PopupHost: 3 reusable owned borderless top-level popup HWNDs
// =========================================================================

#[cfg(windows)]
mod win_popups {
    use std::cell::{Cell, RefCell};
    use std::mem::size_of;
    use std::rc::Rc;
    use std::sync::mpsc::Sender;
    use std::sync::Arc;
    use std::time::Instant;

    use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMWCP_ROUND,
    };
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, EndPaint, GetMonitorInfoW,
        InvalidateRect, MonitorFromRect, SetBkColor, SetTextColor, StretchDIBits, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
        DEFAULT_PITCH, DIB_RGB_COLORS, FF_SWISS, FW_NORMAL, HDC, HGDIOBJ, MONITORINFO,
        MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Controls::WM_MOUSELEAVE;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_SHIFT,
    };
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, GetWindowTextLengthW,
        GetWindowTextW, IsWindow, IsWindowVisible, LoadCursorW, RegisterClassExW, SendMessageW,
        SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, CS_DROPSHADOW, GWLP_USERDATA,
        HTTRANSPARENT, HWND_TOP, IDC_ARROW, MA_NOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER,
        SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_CHAR, WM_COMMAND,
        WM_CTLCOLOREDIT, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEACTIVATE,
        WM_MOUSEMOVE, WM_NCDESTROY, WM_NCHITTEST, WM_PAINT, WM_SETFONT, WNDCLASSEXW, WS_CHILD,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
    };
    use windows_core::{w, HSTRING, PCWSTR};

    use crate::theme::{theme_by_id, Color, ThemeId, ThemeTokens};
    use crate::ui::layout::{scale_px, Rect};

    use super::{
        compute_anchored_popup_rect, compute_find_bar_buttons, compute_find_bar_edit_rect,
        compute_hover_preview_rect, find_bar_size, hit_test_popover, hit_test_region_index,
        popover_preferred_size, render_find_bar_bgra, render_hover_preview_card,
        render_popover_bgra, HoverPreviewData, PopoverData, PopupAction, PopupKind,
    };

    const HOVER_CLASS_NAME: PCWSTR = w!("AnvilBrowserHoverPreview");
    const POPOVER_CLASS_NAME: PCWSTR = w!("AnvilBrowserPopover");
    const FIND_CLASS_NAME: PCWSTR = w!("AnvilBrowserFindBar");
    const FIND_EDIT_CTRL_ID: usize = 2001;
    const FIND_EDIT_SUBCLASS_ID: usize = 2;

    const EM_SETSEL: u32 = 0x00B1;
    const EN_CHANGE: u32 = 0x0300;
    const ES_AUTOHSCROLL: u32 = 0x0080;
    const ES_LEFT: u32 = 0x0000;

    struct HoverState {
        bgra: Vec<u8>,
        width: u32,
        height: u32,
    }

    struct PopoverState {
        kind: Option<PopupKind>,
        data: Option<PopoverData>,
        anchor_rect: Rect,
        theme_id: ThemeId,
        dpi_scale: f32,
        width: u32,
        height: u32,
        hovered_idx: Option<usize>,
        tracking_leave: bool,
        bgra: Vec<u8>,
        action_tx: Sender<PopupAction>,
        wake_ui: Arc<dyn Fn() + Send + Sync>,
        open_flag: Rc<Cell<bool>>,
        last_deactivated: Rc<RefCell<Option<(PopupKind, Instant)>>>,
    }

    struct FindEditStyle {
        brush: Cell<isize>,
        font: Cell<isize>,
        bg_color: Cell<u32>,
        fg_color: Cell<u32>,
    }

    impl FindEditStyle {
        fn new() -> Self {
            Self {
                brush: Cell::new(0),
                font: Cell::new(0),
                bg_color: Cell::new(0),
                fg_color: Cell::new(0x00FF_FFFF),
            }
        }

        fn apply(&self, edit: HWND, theme: &ThemeTokens, dpi_scale: f32) {
            let fallback = if theme.is_dark {
                Color::hex(0x000000)
            } else {
                Color::hex(0xFFFFFF)
            };
            let base_bg = theme.bg.opaque_over(fallback);
            let pop_bg = theme.pop_bg.opaque_over(base_bg);
            let input_bg = theme.input_bg.opaque_over(pop_bg);
            let bg_ref = color_to_colorref(input_bg);
            let fg_ref = color_to_colorref(theme.fg);
            self.bg_color.set(bg_ref.0);
            self.fg_color.set(fg_ref.0);

            let new_brush = unsafe { CreateSolidBrush(bg_ref) };
            let old_brush = self.brush.replace(new_brush.0 as isize);
            if old_brush != 0 {
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(old_brush as *mut _));
                }
            }

            let font_h = -(scale_px(12, dpi_scale).max(10));
            let new_font = unsafe {
                CreateFontW(
                    font_h,
                    0,
                    0,
                    0,
                    FW_NORMAL.0 as i32,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    CLEARTYPE_QUALITY,
                    ((DEFAULT_PITCH.0) | (FF_SWISS.0)) as u32,
                    w!("Segoe UI"),
                )
            };
            if !new_font.0.is_null() {
                unsafe {
                    let _ = SendMessageW(
                        edit,
                        WM_SETFONT,
                        Some(WPARAM(new_font.0 as usize)),
                        Some(LPARAM(1)),
                    );
                }
                let old_font = self.font.replace(new_font.0 as isize);
                if old_font != 0 {
                    unsafe {
                        let _ = DeleteObject(HGDIOBJ(old_font as *mut _));
                    }
                }
            }
            if unsafe { IsWindow(Some(edit)).as_bool() } {
                unsafe {
                    let _ = InvalidateRect(Some(edit), None, true);
                }
            }
        }

        fn destroy(&self, edit: HWND) {
            let old_font = self.font.replace(0);
            if old_font != 0 {
                if unsafe { IsWindow(Some(edit)).as_bool() } {
                    unsafe {
                        let _ = SendMessageW(edit, WM_SETFONT, Some(WPARAM(0)), Some(LPARAM(0)));
                    }
                }
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(old_font as *mut _));
                }
            }
            let old_brush = self.brush.replace(0);
            if old_brush != 0 {
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(old_brush as *mut _));
                }
            }
        }
    }

    impl Drop for FindEditStyle {
        fn drop(&mut self) {
            let old_font = self.font.replace(0);
            if old_font != 0 {
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(old_font as *mut _));
                }
            }
            let old_brush = self.brush.replace(0);
            if old_brush != 0 {
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(old_brush as *mut _));
                }
            }
        }
    }

    struct FindBarState {
        edit_hwnd: HWND,
        edit_style: FindEditStyle,
        theme_id: ThemeId,
        dpi_scale: f32,
        width: u32,
        height: u32,
        hovered_btn: Option<usize>,
        tracking_leave: bool,
        suppress_en_change: bool,
        bgra: Vec<u8>,
        action_tx: Sender<PopupAction>,
        wake_ui: Arc<dyn Fn() + Send + Sync>,
    }

    pub struct PopupHost {
        hover_hwnd: HWND,
        popover_hwnd: HWND,
        find_hwnd: HWND,
        popover_open_flag: Rc<Cell<bool>>,
        hover_visible_flag: Rc<Cell<bool>>,
        find_visible_flag: Rc<Cell<bool>>,
        last_deactivated: Rc<RefCell<Option<(PopupKind, Instant)>>>,
        popover_kind: RefCell<Option<PopupKind>>,
        destroyed: Cell<bool>,
    }

    impl PopupHost {
        pub fn new(
            owner_hwnd: isize,
            action_tx: Sender<PopupAction>,
            wake_ui: Arc<dyn Fn() + Send + Sync>,
        ) -> Result<Self, String> {
            let hmod = unsafe { GetModuleHandleW(None) }
                .map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
            let hinst = HINSTANCE(hmod.0);
            let owner = HWND(owner_hwnd as *mut _);

            register_popup_class(HOVER_CLASS_NAME, hinst, hover_wnd_proc, false);
            register_popup_class(POPOVER_CLASS_NAME, hinst, popover_wnd_proc, true);
            register_popup_class(FIND_CLASS_NAME, hinst, find_wnd_proc, true);

            let hover_hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                    HOVER_CLASS_NAME,
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    248,
                    174,
                    Some(owner),
                    None,
                    Some(hinst),
                    None,
                )
            }
            .map_err(|e| format!("CreateWindowExW hover failed: {e}"))?;

            let popover_hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    POPOVER_CLASS_NAME,
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    260,
                    200,
                    Some(owner),
                    None,
                    Some(hinst),
                    None,
                )
            }
            .map_err(|e| {
                unsafe {
                    let _ = DestroyWindow(hover_hwnd);
                }
                format!("CreateWindowExW popover failed: {e}")
            })?;

            let find_hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    FIND_CLASS_NAME,
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    312,
                    40,
                    Some(owner),
                    None,
                    Some(hinst),
                    None,
                )
            }
            .map_err(|e| {
                unsafe {
                    let _ = DestroyWindow(hover_hwnd);
                    let _ = DestroyWindow(popover_hwnd);
                }
                format!("CreateWindowExW find bar failed: {e}")
            })?;

            let find_edit = unsafe {
                CreateWindowExW(
                    windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(0),
                    w!("EDIT"),
                    w!(""),
                    WS_CHILD
                        | WS_VISIBLE
                        | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                            ES_LEFT | ES_AUTOHSCROLL,
                        ),
                    8,
                    8,
                    180,
                    24,
                    Some(find_hwnd),
                    Some(windows::Win32::UI::WindowsAndMessaging::HMENU(
                        FIND_EDIT_CTRL_ID as *mut _,
                    )),
                    Some(hinst),
                    None,
                )
            }
            .map_err(|e| {
                unsafe {
                    let _ = DestroyWindow(hover_hwnd);
                    let _ = DestroyWindow(popover_hwnd);
                    let _ = DestroyWindow(find_hwnd);
                }
                format!("CreateWindowExW find EDIT failed: {e}")
            })?;

            let _ = unsafe {
                SetWindowSubclass(
                    find_edit,
                    Some(find_edit_subclass_proc),
                    FIND_EDIT_SUBCLASS_ID,
                    find_hwnd.0 as usize,
                )
            };

            let popover_open_flag = Rc::new(Cell::new(false));
            let hover_visible_flag = Rc::new(Cell::new(false));
            let find_visible_flag = Rc::new(Cell::new(false));
            let last_deactivated = Rc::new(RefCell::new(None));

            let hover_state = Box::new(RefCell::new(HoverState {
                bgra: Vec::new(),
                width: 0,
                height: 0,
            }));
            let popover_state = Box::new(RefCell::new(PopoverState {
                kind: None,
                data: None,
                anchor_rect: Rect::ZERO,
                theme_id: ThemeId::OledCarbon,
                dpi_scale: 1.0,
                width: 0,
                height: 0,
                hovered_idx: None,
                tracking_leave: false,
                bgra: Vec::new(),
                action_tx: action_tx.clone(),
                wake_ui: Arc::clone(&wake_ui),
                open_flag: Rc::clone(&popover_open_flag),
                last_deactivated: Rc::clone(&last_deactivated),
            }));
            let find_state = Box::new(RefCell::new(FindBarState {
                edit_hwnd: find_edit,
                edit_style: FindEditStyle::new(),
                theme_id: ThemeId::OledCarbon,
                dpi_scale: 1.0,
                width: 0,
                height: 0,
                hovered_btn: None,
                tracking_leave: false,
                suppress_en_change: false,
                bgra: Vec::new(),
                action_tx,
                wake_ui,
            }));

            unsafe {
                SetWindowLongPtrW(hover_hwnd, GWLP_USERDATA, Box::into_raw(hover_state) as isize);
                SetWindowLongPtrW(
                    popover_hwnd,
                    GWLP_USERDATA,
                    Box::into_raw(popover_state) as isize,
                );
                SetWindowLongPtrW(find_hwnd, GWLP_USERDATA, Box::into_raw(find_state) as isize);
            }

            apply_popup_dwm(hover_hwnd, true);
            apply_popup_dwm(popover_hwnd, true);
            apply_popup_dwm(find_hwnd, true);

            Ok(Self {
                hover_hwnd,
                popover_hwnd,
                find_hwnd,
                popover_open_flag,
                hover_visible_flag,
                find_visible_flag,
                last_deactivated,
                popover_kind: RefCell::new(None),
                destroyed: Cell::new(false),
            })
        }

        pub fn show_hover_preview(
            &self,
            screen_rect: Rect,
            data: HoverPreviewData,
            theme: &ThemeTokens,
            dpi_scale: f32,
        ) {
            if self.destroyed.get() {
                return;
            }
            let mon = monitor_work_bounds(screen_rect);
            let target = compute_hover_preview_rect(screen_rect, mon, dpi_scale);
            let w = target.w.max(1) as u32;
            let h = target.h.max(1) as u32;
            let bgra = render_hover_preview_card(&data, theme, dpi_scale, w, h);

            with_state::<HoverState, _>(self.hover_hwnd, |st| {
                st.bgra = bgra;
                st.width = w;
                st.height = h;
            });
            apply_popup_dwm(self.hover_hwnd, theme.is_dark);
            unsafe {
                let _ = SetWindowPos(
                    self.hover_hwnd,
                    None,
                    target.x,
                    target.y,
                    target.w,
                    target.h,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let _ = InvalidateRect(Some(self.hover_hwnd), None, false);
            }
            self.hover_visible_flag.set(true);
        }

        pub fn hide_hover_preview(&self) {
            if self.destroyed.get() {
                return;
            }
            if unsafe { IsWindow(Some(self.hover_hwnd)).as_bool() } {
                unsafe {
                    let _ = ShowWindow(self.hover_hwnd, SW_HIDE);
                }
            }
            self.hover_visible_flag.set(false);
        }

        pub fn is_hover_visible(&self) -> bool {
            self.hover_visible_flag.get()
        }

        pub fn show_popover(
            &self,
            kind: PopupKind,
            screen_rect: Rect,
            data: PopoverData,
            theme: &ThemeTokens,
            dpi_scale: f32,
        ) {
            if self.destroyed.get() {
                return;
            }
            if matches!(kind, PopupKind::Autocomplete) && data.autocomplete_items.is_empty() {
                self.hide_popover();
                return;
            }
            let is_auto = matches!(kind, PopupKind::Autocomplete);
            let (pref_w, pref_h) = if is_auto {
                let (_, h) = popover_preferred_size(&kind, &data, dpi_scale);
                (screen_rect.w.max(scale_px(280, dpi_scale)), h)
            } else {
                popover_preferred_size(&kind, &data, dpi_scale)
            };
            let mon = monitor_work_bounds(screen_rect);
            let target = compute_anchored_popup_rect(screen_rect, pref_w, pref_h, mon);
            let w = target.w.max(1) as u32;
            let h = target.h.max(1) as u32;
            let bgra = render_popover_bgra(&kind, &data, theme, dpi_scale, w, h, None);

            with_state::<PopoverState, _>(self.popover_hwnd, |st| {
                st.kind = Some(kind.clone());
                st.data = Some(data);
                st.anchor_rect = screen_rect;
                st.theme_id = theme.id;
                st.dpi_scale = dpi_scale;
                st.width = w;
                st.height = h;
                st.hovered_idx = None;
                st.bgra = bgra;
            });
            *self.popover_kind.borrow_mut() = Some(kind);
            *self.last_deactivated.borrow_mut() = None;
            self.popover_open_flag.set(true);

            apply_popup_dwm(self.popover_hwnd, theme.is_dark);
            let flags = if is_auto {
                SWP_NOACTIVATE | SWP_SHOWWINDOW
            } else {
                SWP_SHOWWINDOW
            };
            unsafe {
                let _ = SetWindowPos(
                    self.popover_hwnd,
                    Some(HWND_TOP),
                    target.x,
                    target.y,
                    target.w,
                    target.h,
                    flags,
                );
                let _ = InvalidateRect(Some(self.popover_hwnd), None, false);
            }
        }

        pub fn refresh_popover_if_open(
            &self,
            only_kind: Option<&PopupKind>,
            data: PopoverData,
            theme: &ThemeTokens,
            dpi_scale: f32,
        ) {
            if self.destroyed.get() || !self.popover_open_flag.get() {
                return;
            }
            let updated = with_state::<PopoverState, _>(self.popover_hwnd, |st| {
                let kind = st.kind.as_ref()?;
                if let Some(expected) = only_kind {
                    if kind != expected {
                        return None;
                    }
                }
                let is_auto = matches!(kind, PopupKind::Autocomplete);
                let (pref_w, pref_h) = if is_auto {
                    let (_, h) = popover_preferred_size(kind, &data, dpi_scale);
                    (st.anchor_rect.w.max(scale_px(280, dpi_scale)), h)
                } else {
                    popover_preferred_size(kind, &data, dpi_scale)
                };
                let mon = monitor_work_bounds(st.anchor_rect);
                let target = compute_anchored_popup_rect(st.anchor_rect, pref_w, pref_h, mon);
                let w = target.w.max(1) as u32;
                let h = target.h.max(1) as u32;
                let resized = w != st.width || h != st.height;
                let bgra =
                    render_popover_bgra(kind, &data, theme, dpi_scale, w, h, st.hovered_idx);
                st.data = Some(data);
                st.theme_id = theme.id;
                st.dpi_scale = dpi_scale;
                st.width = w;
                st.height = h;
                st.bgra = bgra;
                Some((resized, target))
            })
            .flatten();
            if let Some((resized, target)) = updated {
                apply_popup_dwm(self.popover_hwnd, theme.is_dark);
                unsafe {
                    if resized {
                        let _ = SetWindowPos(
                            self.popover_hwnd,
                            None,
                            target.x,
                            target.y,
                            target.w,
                            target.h,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                    let _ = InvalidateRect(Some(self.popover_hwnd), None, false);
                }
            }
        }

        pub fn hide_popover(&self) {
            if self.destroyed.get() {
                return;
            }
            if unsafe { IsWindow(Some(self.popover_hwnd)).as_bool() } {
                unsafe {
                    let _ = ShowWindow(self.popover_hwnd, SW_HIDE);
                }
            }
            with_state::<PopoverState, _>(self.popover_hwnd, |st| {
                st.kind = None;
                st.data = None;
                st.hovered_idx = None;
            });
            *self.popover_kind.borrow_mut() = None;
            self.popover_open_flag.set(false);
        }

        pub fn current_popover_kind(&self) -> Option<PopupKind> {
            if self.popover_open_flag.get() {
                self.popover_kind.borrow().clone()
            } else {
                None
            }
        }

        pub fn recently_deactivated_kind(&self, kind: &PopupKind) -> bool {
            self.last_deactivated
                .borrow()
                .as_ref()
                .is_some_and(|(k, ts)| k == kind && ts.elapsed().as_millis() < 220)
        }

        pub fn show_find_bar(&self, screen_rect: Rect, theme: &ThemeTokens, dpi_scale: f32) {
            if self.destroyed.get() {
                return;
            }
            let (bw, bh) = find_bar_size(dpi_scale);
            let mon = monitor_work_bounds(screen_rect);
            let pref_x = screen_rect.right() - bw - scale_px(12, dpi_scale);
            let pref_y = screen_rect.y + scale_px(10, dpi_scale);
            let max_x = (mon.right() - bw).max(mon.x);
            let max_y = (mon.bottom() - bh).max(mon.y);
            let x = pref_x.clamp(mon.x, max_x);
            let y = pref_y.clamp(mon.y, max_y);
            let bgra = render_find_bar_bgra(theme, dpi_scale, bw as u32, bh as u32, None);
            let edit_r = compute_find_bar_edit_rect(bw, bh, dpi_scale);

            let edit_hwnd = with_state::<FindBarState, _>(self.find_hwnd, |st| {
                st.theme_id = theme.id;
                st.dpi_scale = dpi_scale;
                st.width = bw as u32;
                st.height = bh as u32;
                st.hovered_btn = None;
                st.bgra = bgra;
                st.edit_style.apply(st.edit_hwnd, theme, dpi_scale);
                st.edit_hwnd
            });

            apply_popup_dwm(self.find_hwnd, theme.is_dark);
            unsafe {
                let _ = SetWindowPos(
                    self.find_hwnd,
                    Some(HWND_TOP),
                    x,
                    y,
                    bw,
                    bh,
                    SWP_SHOWWINDOW,
                );
                let _ = ShowWindow(self.find_hwnd, SW_SHOW);
                if let Some(eh) = edit_hwnd {
                    let _ = SetWindowPos(
                        eh,
                        None,
                        edit_r.x,
                        edit_r.y,
                        edit_r.w,
                        edit_r.h,
                        SWP_NOZORDER | SWP_SHOWWINDOW,
                    );
                    let _ = SetFocus(Some(eh));
                    let _ = SendMessageW(eh, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                }
                let _ = InvalidateRect(Some(self.find_hwnd), None, false);
            }
            self.find_visible_flag.set(true);
        }

        pub fn apply_theme_to_find_bar(&self, theme: &ThemeTokens, dpi_scale: f32) {
            if self.destroyed.get() || !self.find_visible_flag.get() {
                return;
            }
            with_state::<FindBarState, _>(self.find_hwnd, |st| {
                if st.width == 0 || st.height == 0 {
                    return;
                }
                st.theme_id = theme.id;
                st.dpi_scale = dpi_scale;
                st.bgra = render_find_bar_bgra(theme, dpi_scale, st.width, st.height, st.hovered_btn);
                st.edit_style.apply(st.edit_hwnd, theme, dpi_scale);
            });
            apply_popup_dwm(self.find_hwnd, theme.is_dark);
            unsafe {
                let _ = InvalidateRect(Some(self.find_hwnd), None, false);
            }
        }

        pub fn hide_find_bar(&self) {
            if self.destroyed.get() {
                return;
            }
            with_state::<FindBarState, _>(self.find_hwnd, |st| {
                st.suppress_en_change = true;
                unsafe {
                    let _ = SetWindowTextW(st.edit_hwnd, &HSTRING::from(""));
                }
                st.suppress_en_change = false;
            });
            if unsafe { IsWindow(Some(self.find_hwnd)).as_bool() } {
                unsafe {
                    let _ = ShowWindow(self.find_hwnd, SW_HIDE);
                }
            }
            self.find_visible_flag.set(false);
        }

        pub fn has_open_interactive_popup(&self) -> bool {
            self.popover_open_flag.get()
                || self.find_visible_flag.get()
                || (unsafe { IsWindowVisible(self.popover_hwnd).as_bool() })
                || (unsafe { IsWindowVisible(self.find_hwnd).as_bool() })
        }

        pub fn hover_visible_flag(&self) -> Rc<Cell<bool>> {
            Rc::clone(&self.hover_visible_flag)
        }

        pub fn popover_open_flag(&self) -> Rc<Cell<bool>> {
            Rc::clone(&self.popover_open_flag)
        }

        pub fn find_visible_flag(&self) -> Rc<Cell<bool>> {
            Rc::clone(&self.find_visible_flag)
        }

        pub fn popover_hwnd_raw(&self) -> isize {
            self.popover_hwnd.0 as isize
        }

        pub fn find_hwnd_raw(&self) -> isize {
            self.find_hwnd.0 as isize
        }

        pub fn hide_all(&self) {
            self.hide_hover_preview();
            self.hide_popover();
            self.hide_find_bar();
        }

        pub fn destroy(&self) {
            if self.destroyed.replace(true) {
                return;
            }
            self.popover_open_flag.set(false);
            self.hover_visible_flag.set(false);
            self.find_visible_flag.set(false);
            with_state::<FindBarState, _>(self.find_hwnd, |st| {
                st.edit_style.destroy(st.edit_hwnd);
            });
            for hwnd in [self.hover_hwnd, self.popover_hwnd, self.find_hwnd] {
                if unsafe { IsWindow(Some(hwnd)).as_bool() } {
                    unsafe {
                        let _ = DestroyWindow(hwnd);
                    }
                }
            }
        }
    }

    impl Drop for PopupHost {
        fn drop(&mut self) {
            self.destroy();
        }
    }

    fn register_popup_class(
        name: PCWSTR,
        hinst: HINSTANCE,
        proc_fn: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
        drop_shadow: bool,
    ) {
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: if drop_shadow { CS_DROPSHADOW } else { Default::default() },
            lpfnWndProc: Some(proc_fn),
            hInstance: hinst,
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
            lpszClassName: name,
            ..Default::default()
        };
        let _ = unsafe { RegisterClassExW(&wc) };
    }

    fn apply_popup_dwm(hwnd: HWND, is_dark: bool) {
        let dark: i32 = i32::from(is_dark);
        let round: i32 = DWMWCP_ROUND.0;
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const _ as *const _,
                size_of::<i32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &round as *const _ as *const _,
                size_of::<i32>() as u32,
            );
        }
    }

    fn with_state<T, R>(hwnd: HWND, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const RefCell<T>;
        if ptr.is_null() {
            return None;
        }
        let cell = unsafe { &*ptr };
        let mut guard = cell.try_borrow_mut().ok()?;
        Some(f(&mut *guard))
    }

    fn blit_bgra(hdc: HDC, bgra: &[u8], w: u32, h: u32) {
        let Some(expected) = (w as usize)
            .checked_mul(h as usize)
            .and_then(|px| px.checked_mul(4))
        else {
            return;
        };
        if w == 0 || h == 0 || bgra.len() < expected {
            return;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            StretchDIBits(
                hdc,
                0,
                0,
                w as i32,
                h as i32,
                0,
                0,
                w as i32,
                h as i32,
                Some(bgra.as_ptr() as *const _),
                &bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    }

    fn monitor_work_bounds(anchor: Rect) -> Rect {
        let rc = windows::Win32::Foundation::RECT {
            left: anchor.x,
            top: anchor.y,
            right: anchor.right().max(anchor.x + 1),
            bottom: anchor.bottom().max(anchor.y + 1),
        };
        let mon = unsafe { MonitorFromRect(&rc, MONITOR_DEFAULTTONEAREST) };
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
            Rect::new(
                mi.rcWork.left,
                mi.rcWork.top,
                mi.rcWork.right - mi.rcWork.left,
                mi.rcWork.bottom - mi.rcWork.top,
            )
        } else {
            Rect::new(0, 0, 1920, 1080)
        }
    }

    unsafe extern "system" fn hover_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let _ = with_state::<HoverState, _>(hwnd, |st| {
                    blit_bgra(hdc, &st.bgra, st.width, st.height);
                });
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_NCDESTROY => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<HoverState>;
                if !ptr.is_null() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(ptr));
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe extern "system" fn popover_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_MOUSEACTIVATE => {
                let is_auto = with_state::<PopoverState, _>(hwnd, |st| {
                    matches!(st.kind, Some(PopupKind::Autocomplete))
                })
                .unwrap_or(false);
                if is_auto {
                    LRESULT(MA_NOACTIVATE as isize)
                } else {
                    DefWindowProcW(hwnd, msg, wparam, lparam)
                }
            }
            WM_ACTIVATE => {
                let state = (wparam.0 & 0xFFFF) as u32;
                if state == WA_INACTIVE {
                    let should_hide = with_state::<PopoverState, _>(hwnd, |st| {
                        let is_auto = matches!(st.kind, Some(PopupKind::Autocomplete));
                        if !is_auto && st.open_flag.get() {
                            if let Some(prev_kind) = st.kind.take() {
                                *st.last_deactivated.borrow_mut() =
                                    Some((prev_kind, Instant::now()));
                            }
                            st.data = None;
                            st.hovered_idx = None;
                            st.open_flag.set(false);
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                    if should_hide {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                }
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let _ = with_state::<PopoverState, _>(hwnd, |st| {
                    blit_bgra(hdc, &st.bgra, st.width, st.height);
                });
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let dirty = with_state::<PopoverState, _>(hwnd, |st| {
                    if !st.tracking_leave {
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        if TrackMouseEvent(&mut tme).is_ok() {
                            st.tracking_leave = true;
                        }
                    }
                    let (Some(ref kind), Some(ref data)) = (&st.kind, &st.data) else {
                        return false;
                    };
                    let next = hit_test_region_index(
                        kind,
                        data,
                        st.width as i32,
                        st.height as i32,
                        st.dpi_scale,
                        x,
                        y,
                    );
                    if next != st.hovered_idx {
                        st.hovered_idx = next;
                        let theme = theme_by_id(st.theme_id);
                        st.bgra = render_popover_bgra(
                            kind,
                            data,
                            theme,
                            st.dpi_scale,
                            st.width,
                            st.height,
                            next,
                        );
                        true
                    } else {
                        false
                    }
                })
                .unwrap_or(false);
                if dirty {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                let dirty = with_state::<PopoverState, _>(hwnd, |st| {
                    st.tracking_leave = false;
                    if st.hovered_idx.take().is_some() {
                        if let (Some(ref kind), Some(ref data)) = (&st.kind, &st.data) {
                            let theme = theme_by_id(st.theme_id);
                            st.bgra = render_popover_bgra(
                                kind,
                                data,
                                theme,
                                st.dpi_scale,
                                st.width,
                                st.height,
                                None,
                            );
                            return true;
                        }
                    }
                    false
                })
                .unwrap_or(false);
                if dirty {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let _ = with_state::<PopoverState, _>(hwnd, |st| {
                    let (Some(ref kind), Some(ref data)) = (&st.kind, &st.data) else {
                        return;
                    };
                    if let Some(action) = hit_test_popover(
                        kind,
                        data,
                        st.width as i32,
                        st.height as i32,
                        st.dpi_scale,
                        x,
                        y,
                    ) {
                        let _ = st.action_tx.send(action);
                        (st.wake_ui)();
                    }
                });
                LRESULT(0)
            }
            WM_KEYDOWN => {
                if wparam.0 as u16 == 0x1B {
                    let should_hide = with_state::<PopoverState, _>(hwnd, |st| {
                        let was_open = st.open_flag.get();
                        st.kind = None;
                        st.data = None;
                        st.hovered_idx = None;
                        st.open_flag.set(false);
                        let _ = st.action_tx.send(PopupAction::Dismiss);
                        (st.wake_ui)();
                        was_open
                    })
                    .unwrap_or(false);
                    if should_hide {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_NCDESTROY => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<PopoverState>;
                if !ptr.is_null() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(ptr));
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe extern "system" fn find_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let _ = with_state::<FindBarState, _>(hwnd, |st| {
                    blit_bgra(hdc, &st.bgra, st.width, st.height);
                });
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_CTLCOLOREDIT => {
                let hdc = HDC(wparam.0 as *mut _);
                if let Some(brush_raw) = with_state::<FindBarState, _>(hwnd, |st| {
                    if lparam.0 == st.edit_hwnd.0 as isize {
                        SetBkColor(hdc, COLORREF(st.edit_style.bg_color.get()));
                        SetTextColor(hdc, COLORREF(st.edit_style.fg_color.get()));
                        st.edit_style.brush.get()
                    } else {
                        0
                    }
                }) {
                    if brush_raw != 0 {
                        return LRESULT(brush_raw);
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_COMMAND => {
                let ctrl_id = wparam.0 & 0xFFFF;
                let notify = ((wparam.0 >> 16) & 0xFFFF) as u32;
                if ctrl_id == FIND_EDIT_CTRL_ID && notify == EN_CHANGE {
                    let _ = with_state::<FindBarState, _>(hwnd, |st| {
                        if !st.suppress_en_change {
                            let query = read_hwnd_text(st.edit_hwnd);
                            let _ = st.action_tx.send(PopupAction::FindQuery {
                                query,
                                forward: true,
                            });
                            (st.wake_ui)();
                        }
                    });
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let dirty = with_state::<FindBarState, _>(hwnd, |st| {
                    if !st.tracking_leave {
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        if TrackMouseEvent(&mut tme).is_ok() {
                            st.tracking_leave = true;
                        }
                    }
                    let (prev_r, next_r, close_r) =
                        compute_find_bar_buttons(st.width as i32, st.height as i32, st.dpi_scale);
                    let next = if prev_r.contains(x, y) {
                        Some(0)
                    } else if next_r.contains(x, y) {
                        Some(1)
                    } else if close_r.contains(x, y) {
                        Some(2)
                    } else {
                        None
                    };
                    if next != st.hovered_btn {
                        st.hovered_btn = next;
                        st.bgra = render_find_bar_bgra(
                            theme_by_id(st.theme_id),
                            st.dpi_scale,
                            st.width,
                            st.height,
                            next,
                        );
                        true
                    } else {
                        false
                    }
                })
                .unwrap_or(false);
                if dirty {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                let dirty = with_state::<FindBarState, _>(hwnd, |st| {
                    st.tracking_leave = false;
                    if st.hovered_btn.take().is_some() {
                        st.bgra = render_find_bar_bgra(
                            theme_by_id(st.theme_id),
                            st.dpi_scale,
                            st.width,
                            st.height,
                            None,
                        );
                        return true;
                    }
                    false
                })
                .unwrap_or(false);
                if dirty {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                if vk == 0x1B {
                    let _ = with_state::<FindBarState, _>(hwnd, |st| {
                        let _ = st.action_tx.send(PopupAction::CloseFindBar);
                        (st.wake_ui)();
                    });
                    return LRESULT(0);
                }
                if vk == 0x0D {
                    let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    let _ = with_state::<FindBarState, _>(hwnd, |st| {
                        let query = read_hwnd_text(st.edit_hwnd);
                        let _ = st.action_tx.send(PopupAction::FindQuery {
                            query,
                            forward: !shift,
                        });
                        (st.wake_ui)();
                    });
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let _ = with_state::<FindBarState, _>(hwnd, |st| {
                    let (prev_r, next_r, close_r) =
                        compute_find_bar_buttons(st.width as i32, st.height as i32, st.dpi_scale);
                    if prev_r.contains(x, y) {
                        let query = read_hwnd_text(st.edit_hwnd);
                        let _ = st.action_tx.send(PopupAction::FindQuery {
                            query,
                            forward: false,
                        });
                        (st.wake_ui)();
                        let _ = SetFocus(Some(st.edit_hwnd));
                    } else if next_r.contains(x, y) {
                        let query = read_hwnd_text(st.edit_hwnd);
                        let _ = st.action_tx.send(PopupAction::FindQuery {
                            query,
                            forward: true,
                        });
                        (st.wake_ui)();
                        let _ = SetFocus(Some(st.edit_hwnd));
                    } else if close_r.contains(x, y) {
                        let _ = st.action_tx.send(PopupAction::CloseFindBar);
                        (st.wake_ui)();
                    }
                });
                LRESULT(0)
            }
            WM_NCDESTROY => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<FindBarState>;
                if !ptr.is_null() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    let boxed = Box::from_raw(ptr);
                    if let Ok(st) = boxed.try_borrow() {
                        st.edit_style.destroy(st.edit_hwnd);
                    }
                    drop(boxed);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe extern "system" fn find_edit_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        uid_subclass: usize,
        dw_ref_data: usize,
    ) -> LRESULT {
        let find_hwnd = HWND(dw_ref_data as *mut _);
        match msg {
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                if vk == 0x0D {
                    let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    let _ = with_state::<FindBarState, _>(find_hwnd, |st| {
                        let query = read_hwnd_text(hwnd);
                        let _ = st.action_tx.send(PopupAction::FindQuery {
                            query,
                            forward: !shift,
                        });
                        (st.wake_ui)();
                    });
                    return LRESULT(0);
                }
                if vk == 0x1B {
                    let _ = with_state::<FindBarState, _>(find_hwnd, |st| {
                        let _ = st.action_tx.send(PopupAction::CloseFindBar);
                        (st.wake_ui)();
                    });
                    return LRESULT(0);
                }
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            WM_CHAR => {
                let ch = wparam.0 as u32;
                if ch == 0x0D || ch == 0x0A || ch == 0x1B {
                    return LRESULT(0);
                }
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(hwnd, Some(find_edit_subclass_proc), uid_subclass);
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            _ => DefSubclassProc(hwnd, msg, wparam, lparam),
        }
    }

    fn read_hwnd_text(hwnd: HWND) -> String {
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let copied = unsafe { GetWindowTextW(hwnd, &mut buf) };
        if copied <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..copied as usize])
    }

    fn color_to_colorref(c: Color) -> COLORREF {
        COLORREF((c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16))
    }
}

#[cfg(windows)]
pub use win_popups::PopupHost;

#[cfg(not(windows))]
pub struct PopupHost;

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::theme::{all_themes, theme_by_id};

    fn sample_popover_data() -> PopoverData {
        PopoverData {
            is_private: false,
            current_url: "https://example.com/article".to_string(),
            current_domain: "example.com".to_string(),
            current_tab_blocked: 12,
            total_blocked: 84,
            adblock_enabled: true,
            adblock_paused_on_site: false,
            adblock_refresh_status: None,
            adblock_refreshing: false,
            update_status_text: "Güncel sürümü kullanıyorsunuz".to_string(),
            update_available_version: None,
            update_busy: false,
            is_bookmarked: false,
            ram_mb: 152,
            active_tab_count: 1,
            live_bg_tab_count: 2,
            sleeping_tab_count: 5,
            settings: Settings::default(),
            target_tab_id: Some(7),
            target_tab_pinned: false,
            target_tab_can_sleep: true,
            target_tab_is_visible: false,
            target_tab_can_split: true,
            active_workspace_id: 1,
            workspaces: vec![
                (1, "Genel".to_string(), "GN".to_string()),
                (2, "Video / Flow".to_string(), "VF".to_string()),
                (3, "Oyun".to_string(), "OY".to_string()),
            ],
            bookmarks: vec![Bookmark {
                id: 1,
                url: "https://rust-lang.org/".to_string(),
                title: "Rust".to_string(),
                group_name: "Genel".to_string(),
                created_ms: 1000,
            }],
            history: vec![HistoryEntry {
                id: 1,
                url: "https://example.com/".to_string(),
                title: "Example".to_string(),
                visit_count: 3,
                last_visited_ms: 2000,
            }],
            downloads: vec![DownloadEntry {
                id: 1,
                url: "https://example.com/file.zip".to_string(),
                filename: "file.zip".to_string(),
                dest_path: "C:\\Downloads\\file.zip".to_string(),
                status: "completed".to_string(),
                created_ms: 3000,
            }],
            autocomplete_items: vec![
                AutocompleteEntry {
                    kind_label: "Sekme".to_string(),
                    title: "Example Tab".to_string(),
                    url: "https://example.com/".to_string(),
                    tab_id: Some(2),
                },
                AutocompleteEntry {
                    kind_label: "Yer İmi".to_string(),
                    title: "Rust".to_string(),
                    url: "https://rust-lang.org/".to_string(),
                    tab_id: None,
                },
            ],
        }
    }

    fn collect_actions_for(kind: &PopupKind, data: &PopoverData, dpi: f32) -> Vec<PopupAction> {
        let (w, h) = popover_preferred_size(kind, data, dpi);
        let mut found = Vec::new();
        for y in (0..h).step_by(4) {
            for x in (0..w).step_by(6) {
                if let Some(action) = hit_test_popover(kind, data, w, h, dpi, x, y) {
                    if !found.contains(&action) {
                        found.push(action);
                    }
                }
            }
        }
        found
    }

    #[test]
    fn hover_preview_rect_places_right_and_clamps_including_negative_monitor_x() {
        let primary = Rect::new(0, 0, 1920, 1080);
        let tab = Rect::new(8, 120, 200, 34);
        let placed = compute_hover_preview_rect(tab, primary, 1.0);
        assert_eq!(placed.x, tab.right() + 8);
        assert_eq!(placed.y, tab.y);
        assert_eq!(placed.w, 248);
        assert_eq!(placed.h, 174);

        let hidpi = compute_hover_preview_rect(Rect::new(12, 180, 300, 51), primary, 1.5);
        assert_eq!(hidpi.w, 372);
        assert_eq!(hidpi.h, 261);
        assert_eq!(hidpi.x, 312 + 12);

        let low_tab = Rect::new(8, 1000, 200, 34);
        let low_rect = compute_hover_preview_rect(low_tab, primary, 1.0);
        assert!(low_rect.bottom() <= primary.bottom());
        assert!(low_rect.y >= primary.y);

        let right_tab = Rect::new(1720, 200, 190, 34);
        let right_rect = compute_hover_preview_rect(right_tab, primary, 1.0);
        assert!(right_rect.right() <= primary.right());
        assert!(right_rect.x >= primary.x);

        let left_mon = Rect::new(-1920, 0, 1920, 1080);
        let left_tab = Rect::new(-1912, 150, 200, 34);
        let left_placed = compute_hover_preview_rect(left_tab, left_mon, 1.0);
        assert_eq!(left_placed.x, left_tab.right() + 8);
        assert!(left_placed.x >= left_mon.x && left_placed.right() <= left_mon.right());

        let left_edge_tab = Rect::new(-220, 990, 210, 34);
        let left_edge_placed = compute_hover_preview_rect(left_edge_tab, left_mon, 1.0);
        assert!(left_edge_placed.right() <= left_mon.right());
        assert!(left_edge_placed.x >= left_mon.x);
        assert!(left_edge_placed.bottom() <= left_mon.bottom());
    }

    #[test]
    fn anchored_popup_rect_flips_and_clamps_within_monitor_bounds() {
        let mon = Rect::new(0, 0, 1280, 720);

        let top_anchor = Rect::new(500, 4, 58, 28);
        let below = compute_anchored_popup_rect(top_anchor, 272, 220, mon);
        assert!(below.y >= top_anchor.bottom());
        assert!(below.right() <= mon.right());
        assert!(below.bottom() <= mon.bottom());

        let bottom_anchor = Rect::new(8, 680, 200, 32);
        let above = compute_anchored_popup_rect(bottom_anchor, 352, 420, mon);
        assert!(above.y >= mon.y);
        assert!(above.bottom() <= bottom_anchor.y);
        assert!(above.x >= mon.x && above.right() <= mon.right());

        let right_anchor = Rect::new(1210, 4, 34, 28);
        let right_aligned = compute_anchored_popup_rect(right_anchor, 256, 260, mon);
        assert!(right_aligned.right() <= mon.right());
        assert!(right_aligned.x >= mon.x);

        let neg_mon = Rect::new(-1280, 0, 1280, 720);
        let neg_anchor = Rect::new(-80, 680, 60, 32);
        let neg_rect = compute_anchored_popup_rect(neg_anchor, 300, 250, neg_mon);
        assert!(neg_rect.x >= neg_mon.x && neg_rect.right() <= neg_mon.right());
        assert!(neg_rect.y >= neg_mon.y && neg_rect.bottom() <= neg_mon.bottom());
    }

    #[test]
    fn render_hover_preview_card_handles_active_jpeg_and_sleeping_placeholder_across_themes() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "anvil_popup_preview_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let jpg_path = tmp_dir.join("tab-1.jpg");

        let mut img = image::RgbImage::new(240, 140);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = image::Rgb([
                ((x * 255) / 240) as u8,
                ((y * 255) / 140) as u8,
                160,
            ]);
        }
        img.save_with_format(&jpg_path, image::ImageFormat::Jpeg)
            .expect("save synthetic JPEG preview");

        let active_data = HoverPreviewData {
            tab_id: 1,
            title: "Rust Dili — Sistem Programlama".to_string(),
            domain: "rust-lang.org".to_string(),
            status_label: "Aktif".to_string(),
            is_sleeping: false,
            preview_path: Some(jpg_path.clone()),
        };
        let sleeping_data = HoverPreviewData {
            tab_id: 2,
            title: "Uyuyan Sekme — İstanbul Arşivi".to_string(),
            domain: "example.com".to_string(),
            status_label: "Uykuda · 0 MB".to_string(),
            is_sleeping: true,
            preview_path: None,
        };

        for tid in [ThemeId::OledCarbon, ThemeId::FrostedGlass, ThemeId::NordicTeal] {
            let theme = theme_by_id(tid);
            let active_buf = render_hover_preview_card(&active_data, theme, 1.0, 248, 174);
            assert_eq!(active_buf.len(), 248 * 174 * 4);
            let sleep_buf = render_hover_preview_card(&sleeping_data, theme, 1.0, 248, 174);
            assert_eq!(sleep_buf.len(), 248 * 174 * 4);
            assert_ne!(active_buf, sleep_buf);

            for buf in [&active_buf, &sleep_buf] {
                let mut distinct = HashSet::new();
                for px in buf.as_chunks::<4>().0 {
                    assert_eq!(px[3], 255, "hover card pixels must be opaque over base bg");
                    distinct.insert((px[0], px[1], px[2]));
                }
                assert!(
                    distinct.len() >= 10,
                    "theme {:?} rendered too few colors ({})",
                    tid,
                    distinct.len()
                );
            }
        }

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn popover_hit_testing_covers_all_eight_themes_shield_ram_and_tab_context_menu() {
        let data = sample_popover_data();

        let settings_actions = collect_actions_for(&PopupKind::SettingsDrawer, &data, 1.0);
        for theme in all_themes() {
            assert!(
                settings_actions.contains(&PopupAction::SelectTheme(theme.id)),
                "missing SelectTheme tile for {:?}",
                theme.id
            );
        }
        assert!(settings_actions.contains(&PopupAction::RefreshAdblockLists));
        assert!(settings_actions.contains(&PopupAction::SetSearchEngine(SearchEngine::Brave)));
        assert!(settings_actions.contains(&PopupAction::SetAutoSleepMinutes(0)));
        assert!(settings_actions.contains(&PopupAction::SetAutoSleepMinutes(5)));
        assert!(settings_actions.contains(&PopupAction::AddNeverSleepDomain("example.com".to_string())));

        let shield_actions = collect_actions_for(&PopupKind::ShieldMenu, &data, 1.0);
        assert!(shield_actions.contains(&PopupAction::ToggleAdblockSite("example.com".to_string())));
        assert!(shield_actions.contains(&PopupAction::ToggleAdblockGlobal));

        let ram_actions = collect_actions_for(&PopupKind::RamMenu, &data, 1.0);
        assert!(ram_actions.contains(&PopupAction::SleepAllInactive));

        let ctx_actions = collect_actions_for(&PopupKind::TabContextMenu(7), &data, 1.0);
        assert!(ctx_actions.contains(&PopupAction::TogglePinTab(7)));
        assert!(ctx_actions.contains(&PopupAction::SleepTabNow(7)));
        assert!(ctx_actions.contains(&PopupAction::OpenTabInSplit(7)));
        assert!(ctx_actions.contains(&PopupAction::MoveTabWorkspace(7, 2)));
        assert!(ctx_actions.contains(&PopupAction::MoveTabWorkspace(7, 3)));
        assert!(ctx_actions.contains(&PopupAction::DuplicateTab(7)));
        assert!(ctx_actions.contains(&PopupAction::CloseTab(7)));

        let mut priv_data = data.clone();
        priv_data.is_private = true;
        let priv_menu = collect_actions_for(&PopupKind::MainMenu, &priv_data, 1.0);
        assert!(!priv_menu.contains(&PopupAction::ToggleBookmark));
        assert!(priv_menu.contains(&PopupAction::OpenSettings));

        let priv_settings = collect_actions_for(&PopupKind::SettingsDrawer, &priv_data, 1.0);
        assert!(
            !priv_settings
                .iter()
                .any(|a| matches!(a, PopupAction::AddNeverSleepDomain(_))),
            "private mode SettingsDrawer must not emit AddNeverSleepDomain"
        );
        assert!(
            !priv_settings
                .iter()
                .any(|a| matches!(a, PopupAction::RemoveNeverSleepDomain(_))),
            "private mode SettingsDrawer must not emit RemoveNeverSleepDomain"
        );

        let lib_actions =
            collect_actions_for(&PopupKind::LibraryDrawer(LibraryTab::Bookmarks), &data, 1.0);
        assert!(lib_actions.contains(&PopupAction::Navigate("https://rust-lang.org/".to_string())));
        assert!(lib_actions.contains(&PopupAction::RemoveBookmark("https://rust-lang.org/".to_string())));
        assert!(lib_actions.contains(&PopupAction::OpenLibrary(LibraryTab::History)));
        assert!(lib_actions.contains(&PopupAction::OpenLibrary(LibraryTab::Downloads)));

        let auto_actions = collect_actions_for(&PopupKind::Autocomplete, &data, 1.0);
        assert!(auto_actions.contains(&PopupAction::SwitchToTab(2)));
        assert!(auto_actions.contains(&PopupAction::Navigate("https://rust-lang.org/".to_string())));

        let (_, base_h) = popover_preferred_size(&PopupKind::SettingsDrawer, &data, 1.0);
        let mut status_data = data.clone();
        status_data.adblock_refresh_status = Some("Güncellendi (54000 kural)".to_string());
        let (_, status_h) = popover_preferred_size(&PopupKind::SettingsDrawer, &status_data, 1.0);
        assert!(status_h > base_h);

        let frosted = theme_by_id(ThemeId::FrostedGlass);
        let (sw, sh) = popover_preferred_size(&PopupKind::SettingsDrawer, &data, 1.0);
        let buf = render_popover_bgra(
            &PopupKind::SettingsDrawer,
            &data,
            frosted,
            1.0,
            sw as u32,
            sh as u32,
            None,
        );
        assert_eq!(buf.len(), (sw * sh * 4) as usize);
        assert!(buf.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
    }

    #[test]
    fn settings_drawer_hit_tests_check_and_install_update_actions() {
        let mut data = sample_popover_data();
        let idle_actions = collect_actions_for(&PopupKind::SettingsDrawer, &data, 1.0);
        assert!(idle_actions.contains(&PopupAction::CheckForUpdates));
        assert!(!idle_actions.contains(&PopupAction::InstallUpdate));

        data.update_busy = true;
        let busy_actions = collect_actions_for(&PopupKind::SettingsDrawer, &data, 1.0);
        assert!(!busy_actions.contains(&PopupAction::CheckForUpdates));
        assert!(!busy_actions.contains(&PopupAction::InstallUpdate));

        data.update_busy = false;
        data.update_available_version = Some("0.2.0".to_string());
        data.update_status_text = "Yeni sürüm hazır: v0.2.0".to_string();
        let avail_actions = collect_actions_for(&PopupKind::SettingsDrawer, &data, 1.0);
        assert!(avail_actions.contains(&PopupAction::InstallUpdate));
        assert!(!avail_actions.contains(&PopupAction::CheckForUpdates));

        // Max height stays compact for 1366x768 @ 125% DPI and all regions stay inside bounds with no overlap.
        data.settings.never_sleep_domains = ["a.com", "b.com", "c.com", "d.com"]
            .into_iter()
            .map(String::from)
            .collect();
        data.adblock_refresh_status = Some("Güncellendi (54000 kural)".to_string());
        let (w, h) = popover_preferred_size(&PopupKind::SettingsDrawer, &data, 1.0);
        assert!(h <= 545, "SettingsDrawer height {h} exceeds 545 logical px");
        let regions = build_popover_regions(&PopupKind::SettingsDrawer, &data, w, h, 1.0);
        for (i, a) in regions.iter().enumerate() {
            assert!(
                a.rect.x >= 0 && a.rect.y >= 0 && a.rect.right() <= w && a.rect.bottom() <= h,
                "region {i} {:?} overflows {w}x{h}",
                a.rect
            );
            for (j, b) in regions.iter().enumerate().skip(i + 1) {
                let overlap_x = a.rect.x.max(b.rect.x) < a.rect.right().min(b.rect.right());
                let overlap_y = a.rect.y.max(b.rect.y) < a.rect.bottom().min(b.rect.bottom());
                assert!(
                    !(overlap_x && overlap_y),
                    "regions {i} {:?} and {j} {:?} overlap",
                    a.rect,
                    b.rect
                );
            }
        }
    }

    #[test]
    fn active_pill_labels_meet_wcag_aa_contrast_across_all_eight_themes() {
        use crate::theme::contrast_ratio;

        let backdrops = [Color::hex(0x000000), Color::hex(0xFFFFFF)];
        for theme in all_themes() {
            for backdrop in backdrops {
                let base_bg = theme.bg.opaque_over(backdrop);
                let pop_bg = theme.pop_bg.opaque_over(base_bg);
                let accent_soft = theme.accent_soft.opaque_over(pop_bg);
                let accent_border = theme.accent_border.opaque_over(pop_bg);

                let soft_ratio = contrast_ratio(theme.fg, accent_soft);
                assert!(
                    soft_ratio >= 4.5,
                    "{} active pill fg/accent_soft over {} contrast {:.2} < 4.5",
                    theme.name,
                    backdrop.to_hex_rgb(),
                    soft_ratio
                );
                let border_ratio = contrast_ratio(theme.fg, accent_border);
                assert!(
                    border_ratio >= 4.5,
                    "{} active pill fg/accent_border over {} contrast {:.2} < 4.5",
                    theme.name,
                    backdrop.to_hex_rgb(),
                    border_ratio
                );
            }
        }
    }
}
