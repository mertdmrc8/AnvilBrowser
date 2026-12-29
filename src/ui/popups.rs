use std::cell::RefCell;
use std::path::{Path, PathBuf};

use image::imageops::FilterType;

use crate::config::{NewTabBehavior, SearchEngine, Settings, StartupBehavior, TabBarPosition};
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
const MAX_NEVER_SLEEP_CHIPS: usize = 16;
const MAX_SAVED_PASSWORD_ROWS: usize = 50;
const MAX_MATCHING_PASSWORD_ROWS: usize = 8;
const SETTINGS_W_LOGICAL: i32 = 640;
const SETTINGS_H_LOGICAL: i32 = 560;
const SETTINGS_RAIL_W_LOGICAL: i32 = 152;
const SETTINGS_HDR_H_LOGICAL: i32 = 44;
const DWM_BORDER_COLOR_ATTR: u32 = 34;

thread_local! {
    static POPUP_RENDERER: RefCell<ChromeRenderer> = RefCell::new(ChromeRenderer::new());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryTab {
    Bookmarks,
    History,
    Downloads,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsCategory {
    General,
    Appearance,
    Passwords,
    Performance,
    Privacy,
    Updates,
}

impl SettingsCategory {
    pub const ALL: [SettingsCategory; 6] = [
        SettingsCategory::General,
        SettingsCategory::Appearance,
        SettingsCategory::Passwords,
        SettingsCategory::Performance,
        SettingsCategory::Privacy,
        SettingsCategory::Updates,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsCategory::General => "Genel",
            SettingsCategory::Appearance => "Görünüm",
            SettingsCategory::Passwords => "Şifreler",
            SettingsCategory::Performance => "Performans",
            SettingsCategory::Privacy => "Gizlilik",
            SettingsCategory::Updates => "Güncelleme",
        }
    }

    pub fn icon(self) -> IconId {
        match self {
            SettingsCategory::General => IconId::Globe,
            SettingsCategory::Appearance => IconId::Split,
            SettingsCategory::Passwords => IconId::Key,
            SettingsCategory::Performance => IconId::Sleep,
            SettingsCategory::Privacy => IconId::Shield,
            SettingsCategory::Updates => IconId::Reload,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PopupKind {
    ShieldMenu,
    RamMenu,
    MainMenu,
    SettingsDrawer(SettingsCategory),
    PasswordsPopover,
    LibraryDrawer(LibraryTab),
    Autocomplete,
    TabContextMenu(TabId),
    CommandPalette,
    FindBar,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandEntry {
    pub icon: IconId,
    pub title: String,
    pub subtitle: String,
    pub badge: Option<String>,
    pub action: PopupAction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasswordSummary {
    pub id: i64,
    pub site_name: String,
    pub host: String,
    pub username: String,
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
    ToggleMuteTab(TabId),
    ReloadTab(TabId),
    CopyTabUrl(TabId),
    BookmarkTab(TabId),
    SleepTabNow(TabId),
    OpenTabInSplit(TabId),
    MoveTabWorkspace(TabId, WorkspaceId),
    DuplicateTab(TabId),
    CloseTabsToRight(TabId),
    CloseOtherTabs(TabId),
    ReopenClosedTab,
    CloseTab(TabId),
    Navigate(String),
    SwitchToTab(TabId),
    OpenLibrary(LibraryTab),
    OpenCommandPalette,
    CommandPaletteQuery(String),
    OpenSettings,
    SetSettingsCategory(SettingsCategory),
    SetHomepage(String),
    SetHomepageToCurrent,
    SetNewTabBehavior(NewTabBehavior),
    SetStartupBehavior(StartupBehavior),
    SetDefaultZoomPercent(u16),
    SetTabBarPosition(TabBarPosition),
    SetSidebarExpanded(bool),
    ToggleHoverPreview,
    ToggleShowHomeButton,
    ToggleShowRamPill,
    ToggleShowWorkspaces,
    SetWorkspaceGraceSeconds(u32),
    SleepBackgroundTabsNow,
    TogglePasswordAutosave,
    ToggleGeneralAutofill,
    ImportPasswordsCsv,
    DeleteSavedPassword(i64),
    ClearAllPasswords,
    AutofillPassword(i64),
    CopyPassword(i64),
    RemoveAdblockPausedDomain(String),
    ToggleClearHistoryOnExit,
    ClearHistoryNow,
    ClearPreviewCacheNow,
    PickDownloadDir,
    ResetDownloadDir,
    ToggleAutoCheckUpdates,
    OpenPrivateWindow,
    OpenDevTools,
    ToggleBookmark,
    RemoveBookmark(String),
    FindQuery { query: String, forward: bool },
    FindToggleCase,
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
    pub target_muted: bool,
    pub target_tab_can_sleep: bool,
    pub target_tab_is_visible: bool,
    pub target_tab_can_split: bool,
    pub target_has_right_tabs: bool,
    pub target_has_other_tabs: bool,
    pub can_reopen_closed: bool,
    pub target_is_focused: bool,
    pub command_palette_items: Vec<CommandEntry>,
    pub command_palette_query: String,
    pub active_workspace_id: WorkspaceId,
    pub workspaces: Vec<(WorkspaceId, String, String)>,
    pub bookmarks: Vec<Bookmark>,
    pub history: Vec<HistoryEntry>,
    pub downloads: Vec<DownloadEntry>,
    pub autocomplete_items: Vec<AutocompleteEntry>,
    pub matching_passwords: Vec<PasswordSummary>,
    pub saved_passwords: Vec<PasswordSummary>,
    pub saved_password_count: usize,
    pub confirm_clear_passwords: bool,
    pub password_import_status: Option<String>,
    pub privacy_status: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HitRegion {
    rect: Rect,
    action: Option<PopupAction>,
    kind: RegionKind,
    clip: Option<Rect>,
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
    ToggleRow {
        label: String,
        on: bool,
    },
    CategoryRow {
        icon: IconId,
        label: String,
        active: bool,
    },
    PasswordCard {
        site_name: String,
        username: String,
    },
    PasswordRow {
        site_name: String,
        username: String,
    },
    InfoBox {
        text: String,
        mono: bool,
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
/// Places a DPI-scaled `248x174` card to the right of `tab_screen_rect` + `8px` gap
/// (or below `tab_screen_rect` when `below_anchor` is `true` for top-tabs mode),
/// flipping when near the monitor edge and clamping strictly inside `monitor_bounds`.
pub fn compute_hover_preview_rect_at(
    tab_screen_rect: Rect,
    monitor_bounds: Rect,
    dpi_scale: f32,
    below_anchor: bool,
) -> Rect {
    let dpi = safe_dpi(dpi_scale);
    let raw_w = scale_px(HOVER_CARD_WIDTH_LOGICAL, dpi);
    let raw_h = scale_px(HOVER_CARD_HEIGHT_LOGICAL, dpi);
    let gap = scale_px(HOVER_CARD_GAP_LOGICAL, dpi);

    if monitor_bounds.is_empty() {
        return if below_anchor {
            Rect::new(tab_screen_rect.x, tab_screen_rect.bottom() + gap, raw_w, raw_h)
        } else {
            Rect::new(tab_screen_rect.right() + gap, tab_screen_rect.y, raw_w, raw_h)
        };
    }

    let card_w = raw_w.min(monitor_bounds.w.max(1));
    let card_h = raw_h.min(monitor_bounds.h.max(1));

    if below_anchor {
        let max_x = (monitor_bounds.right() - card_w).max(monitor_bounds.x);
        let x = tab_screen_rect.x.clamp(monitor_bounds.x, max_x);
        let below_y = tab_screen_rect.bottom() + gap;
        let above_y = tab_screen_rect.y - gap - card_h;
        let pref_y = if below_y + card_h <= monitor_bounds.bottom() {
            below_y
        } else if above_y >= monitor_bounds.y {
            above_y
        } else {
            below_y
        };
        let max_y = (monitor_bounds.bottom() - card_h).max(monitor_bounds.y);
        let y = pref_y.clamp(monitor_bounds.y, max_y);
        return Rect::new(x, y, card_w, card_h);
    }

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

/// Computes the screen-space bounds for the non-activating tab hover preview card
/// placed to the right of left-rail tabs.
pub fn compute_hover_preview_rect(
    tab_screen_rect: Rect,
    monitor_bounds: Rect,
    dpi_scale: f32,
) -> Rect {
    compute_hover_preview_rect_at(tab_screen_rect, monitor_bounds, dpi_scale, false)
}

pub fn tooltip_preferred_size(text: &str, dpi_scale: f32) -> (i32, i32) {
    let dpi = safe_dpi(dpi_scale);
    let char_count = text.chars().count().clamp(1, 72) as f32;
    let w = ((char_count * 6.4 + 20.0) * dpi).round() as i32;
    (w.clamp(scale_px(56, dpi), scale_px(320, dpi)), scale_px(28, dpi))
}

pub fn compute_tooltip_rect(
    anchor_screen_rect: Rect,
    tip_w: i32,
    tip_h: i32,
    monitor_bounds: Rect,
) -> Rect {
    let raw_w = tip_w.max(1);
    let raw_h = tip_h.max(1);
    let gap = 6;
    if monitor_bounds.is_empty() {
        return Rect::new(anchor_screen_rect.x, anchor_screen_rect.bottom() + gap, raw_w, raw_h);
    }
    let w = raw_w.min(monitor_bounds.w.max(1));
    let h = raw_h.min(monitor_bounds.h.max(1));
    let max_x = (monitor_bounds.right() - w).max(monitor_bounds.x);
    let max_y = (monitor_bounds.bottom() - h).max(monitor_bounds.y);

    // Narrow vertical buttons hugging the left edge show tooltips to their right so the icon stays visible.
    if anchor_screen_rect.x - monitor_bounds.x < 72 && anchor_screen_rect.w <= 68 {
        let right_x = anchor_screen_rect.right() + gap;
        if right_x + w <= monitor_bounds.right() {
            let cy = anchor_screen_rect.y + (anchor_screen_rect.h - h) / 2;
            return Rect::new(right_x, cy.clamp(monitor_bounds.y, max_y), w, h);
        }
    }

    let cx = anchor_screen_rect.x + (anchor_screen_rect.w - w) / 2;
    let x = cx.clamp(monitor_bounds.x, max_x);
    let below_y = anchor_screen_rect.bottom() + gap;
    let above_y = anchor_screen_rect.y - gap - h;
    let y = if below_y + h <= monitor_bounds.bottom() {
        below_y
    } else if above_y >= monitor_bounds.y {
        above_y
    } else {
        below_y
    }
    .clamp(monitor_bounds.y, max_y);
    Rect::new(x, y, w, h)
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
    (scale_px(396, dpi), scale_px(40, dpi))
}

pub fn compute_find_bar_controls(
    bar_w: i32,
    bar_h: i32,
    dpi_scale: f32,
) -> (Rect, Rect, Rect, Rect, Rect, Rect) {
    let dpi = safe_dpi(dpi_scale);
    let pad = scale_px(8, dpi);
    let btn_sz = scale_px(24, dpi);
    let btn_gap = scale_px(3, dpi);
    let case_w = scale_px(28, dpi);
    let counter_w = scale_px(44, dpi);
    let y = (bar_h - btn_sz) / 2;
    let close_x = bar_w - pad - btn_sz;
    let next_x = close_x - btn_gap - btn_sz;
    let prev_x = next_x - btn_gap - btn_sz;
    let case_x = prev_x - btn_gap - case_w;
    let counter_x = case_x - btn_gap - counter_w;
    let edit_right = counter_x - scale_px(6, dpi);
    let edit_w = (edit_right - pad).max(48);
    let edit_h = (bar_h - scale_px(12, dpi)).max(18);
    (
        Rect::new(pad, (bar_h - edit_h) / 2, edit_w, edit_h),
        Rect::new(counter_x, y, counter_w, btn_sz),
        Rect::new(case_x, y, case_w, btn_sz),
        Rect::new(prev_x, y, btn_sz, btn_sz),
        Rect::new(next_x, y, btn_sz, btn_sz),
        Rect::new(close_x, y, btn_sz, btn_sz),
    )
}

pub fn compute_find_bar_edit_rect(bar_w: i32, bar_h: i32, dpi_scale: f32) -> Rect {
    compute_find_bar_controls(bar_w, bar_h, dpi_scale).0
}

pub fn compute_find_bar_buttons(bar_w: i32, bar_h: i32, dpi_scale: f32) -> (Rect, Rect, Rect) {
    let (_, _, _, prev_r, next_r, close_r) = compute_find_bar_controls(bar_w, bar_h, dpi_scale);
    (prev_r, next_r, close_r)
}

pub fn compute_palette_edit_rect(width: i32, dpi_scale: f32) -> Rect {
    let dpi = safe_dpi(dpi_scale);
    let pad = scale_px(12, dpi);
    let icon_gap = scale_px(24, dpi);
    let x = pad + icon_gap;
    let w = (width - pad - x).max(60);
    Rect::new(x, scale_px(14, dpi), w, scale_px(26, dpi))
}

pub fn popover_preferred_size(kind: &PopupKind, data: &PopoverData, dpi_scale: f32) -> (i32, i32) {
    let dpi = safe_dpi(dpi_scale);
    let s = |v: i32| scale_px(v, dpi);
    match kind {
        PopupKind::ShieldMenu => (s(276), s(212)),
        PopupKind::RamMenu => (s(272), s(188)),
        PopupKind::MainMenu => {
            let rows = if data.is_private { 8 } else { 9 };
            (s(264), s(16 + rows * 32 + 27))
        }
        PopupKind::SettingsDrawer(_) => (s(SETTINGS_W_LOGICAL), s(SETTINGS_H_LOGICAL)),
        PopupKind::PasswordsPopover => {
            let count = data.matching_passwords.len().min(MAX_MATCHING_PASSWORD_ROWS);
            let body_h = if count == 0 {
                104
            } else {
                (count as i32) * 76 + ((count as i32 - 1).max(0)) * 8
            };
            let h = (66 + body_h + 14).min(460);
            (s(320), s(h))
        }
        PopupKind::LibraryDrawer(_) => (s(364), s(418)),
        PopupKind::Autocomplete => {
            let count = data.autocomplete_items.len().min(MAX_AUTOCOMPLETE_ITEMS);
            let h = if count == 0 { 0 } else { 12 + count * 38 };
            (s(380), s(h as i32))
        }
        PopupKind::CommandPalette => {
            let visible = data.command_palette_items.len().clamp(1, 9) as i32;
            (s(540), s(58 + visible * 42 + 12))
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
            (s(252), s(16 + 8 * 30 + ws_section + 20 + 4 * 30 + 8))
        }
        PopupKind::FindBar => find_bar_size(dpi),
    }
}

fn build_popover_regions_with_scroll(
    kind: &PopupKind,
    data: &PopoverData,
    width: i32,
    height: i32,
    dpi_scale: f32,
    scroll_offset: i32,
) -> (Vec<HitRegion>, i32, Option<Rect>) {
    let dpi = safe_dpi(dpi_scale);
    let s = |v: i32| scale_px(v, dpi);
    let pad = s(12);
    let inner_w = (width - 2 * pad).max(40);
    let mut regions = Vec::new();
    let mut max_scroll = 0;
    let mut content_clip = None;

    match kind {
        PopupKind::ShieldMenu => {
            let active = data.adblock_enabled && !data.adblock_paused_on_site;
            let y0 = pad;
            let toggle_w = s(50);
            let toggle_h = s(22);
            regions.push(HitRegion {
                clip: None,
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
                clip: None,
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
                clip: None,
                rect: Rect::new(pad, stat_y, stat_w, s(50)),
                action: None,
                kind: RegionKind::StatBox {
                    label: "Bu Sekme".to_string(),
                    value: data.current_tab_blocked.to_string(),
                },
            });
            regions.push(HitRegion {
                clip: None,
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
                clip: None,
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
                clip: None,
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
                clip: None,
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
                clip: None,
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
                clip: None,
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
                clip: None,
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
                clip: None,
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
                clip: None,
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
                clip: None,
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
                clip: None,
                    rect: Rect::new(pad, *y + s(4), inner_w, 1),
                    action: None,
                    kind: RegionKind::Divider,
                });
                *y += s(9);
            };
            push_row(
                &mut regions,
                &mut y,
                IconId::Bolt,
                "Komut Paleti",
                "Ctrl+K",
                PopupAction::OpenCommandPalette,
            );

            push_divider(&mut regions, &mut y);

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
                "Ctrl+H",
                PopupAction::OpenLibrary(LibraryTab::History),
            );
            push_row(
                &mut regions,
                &mut y,
                IconId::Download,
                "İndirmeler",
                "Ctrl+J",
                PopupAction::OpenLibrary(LibraryTab::Downloads),
            );
            push_row(
                &mut regions,
                &mut y,
                IconId::Key,
                "Şifre Kasası",
                "",
                PopupAction::Navigate(crate::config::PASSWORDS_PAGE_URL.to_string()),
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
                "Ctrl+,",
                PopupAction::OpenSettings,
            );
        }

        PopupKind::SettingsDrawer(active_cat) => {
            let hdr_h = s(SETTINGS_HDR_H_LOGICAL).min(height);
            let rail_w = s(SETTINGS_RAIL_W_LOGICAL).min(width / 2);
            let h_pad = s(16);

            let full_btn_w = s(176);
            let close_sz = s(28);
            let full_btn_x = width - s(12) - close_sz - s(8) - full_btn_w;
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(h_pad, s(8), (full_btn_x - h_pad - s(8)).max(40), hdr_h - s(16)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "Ayarlar".to_string(),
                    font_logical: 15,
                    bold: true,
                    mono: false,
                    muted: false,
                    align: TextAlign::Left,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(full_btn_x, (hdr_h - s(26)) / 2, full_btn_w, s(26)),
                action: Some(PopupAction::Navigate(crate::config::SETTINGS_PAGE_URL.to_string())),
                kind: RegionKind::PillButton {
                    label: "Tüm Ayarları Aç (Tam Sayfa)".to_string(),
                    active: false,
                    primary: false,
                    disabled: false,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(width - s(12) - close_sz, (hdr_h - close_sz) / 2, close_sz, close_sz),
                action: Some(PopupAction::Dismiss),
                kind: RegionKind::IconButton {
                    icon: IconId::Close,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(0, hdr_h, width, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(rail_w, hdr_h + 1, 1, (height - hdr_h - 1).max(0)),
                action: None,
                kind: RegionKind::Divider,
            });

            let mut ry = hdr_h + s(12);
            let cat_w = (rail_w - s(20)).max(60);
            let cat_h = s(34);
            let cat_gap = s(5);
            for cat in SettingsCategory::ALL {
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(s(10), ry, cat_w, cat_h),
                    action: Some(PopupAction::SetSettingsCategory(cat)),
                    kind: RegionKind::CategoryRow {
                        icon: cat.icon(),
                        label: cat.label().to_string(),
                        active: cat == *active_cat,
                    },
                });
                ry += cat_h + cat_gap;
            }

            let pane_clip = Rect::new(
                rail_w + 1,
                hdr_h + 1,
                (width - rail_w - 1).max(1),
                (height - hdr_h - 1).max(1),
            );
            let px = pane_clip.x + s(18);
            let pw = (pane_clip.right() - s(20) - px).max(120);
            let mut y = pane_clip.y + s(16);
            let mut pane_regions: Vec<HitRegion> = Vec::new();

            let push_section = |list: &mut Vec<HitRegion>, yy: &mut i32, title: &str| {
                list.push(HitRegion {
                    clip: Some(pane_clip),
                    rect: Rect::new(px, *yy, pw, s(16)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: title.to_string(),
                        font_logical: 9,
                        bold: true,
                        mono: false,
                        muted: true,
                        align: TextAlign::Left,
                    },
                });
                *yy += s(20);
            };
            let push_toggle_row = |list: &mut Vec<HitRegion>,
                                   yy: &mut i32,
                                   label: &str,
                                   on: bool,
                                   action: PopupAction| {
                let row_h = s(36);
                list.push(HitRegion {
                    clip: Some(pane_clip),
                    rect: Rect::new(px, *yy, pw, row_h),
                    action: Some(action),
                    kind: RegionKind::ToggleRow {
                        label: label.to_string(),
                        on,
                    },
                });
                *yy += row_h + s(6);
            };

            match active_cat {
                SettingsCategory::General => {
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(24)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: "Genel".to_string(),
                            font_logical: 14,
                            bold: true,
                            mono: false,
                            muted: false,
                            align: TextAlign::Left,
                        },
                    });
                    y += s(34);

                    push_section(&mut pane_regions, &mut y, "BAŞLANGIÇTA");
                    let gap = s(8);
                    let bw3 = (pw - 2 * gap) / 3;
                    for (idx, (beh, lbl)) in [
                        (StartupBehavior::RestoreSession, "Son Oturum"),
                        (StartupBehavior::OpenHomepage, "Anasayfa"),
                        (StartupBehavior::OpenNewTab, "Yeni Sekme"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + idx as i32 * (bw3 + gap), y, bw3, s(32)),
                            action: Some(PopupAction::SetStartupBehavior(beh)),
                            kind: RegionKind::PillButton {
                                label: lbl.to_string(),
                                active: data.settings.startup_behavior == beh,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(46);

                    push_section(&mut pane_regions, &mut y, "ANASAYFA");
                    let hp_text = if data.settings.homepage_url.trim().is_empty() {
                        crate::config::HOME_PAGE_URL.to_string()
                    } else {
                        data.settings.homepage_url.clone()
                    };
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(34)),
                        action: None,
                        kind: RegionKind::InfoBox {
                            text: hp_text,
                            mono: true,
                        },
                    });
                    y += s(42);
                    let can_set_current = !data.current_url.trim().is_empty()
                        && (data.current_url.starts_with("http://")
                            || data.current_url.starts_with("https://")
                            || data.current_url == crate::config::HOME_PAGE_URL);
                    for (idx, (lbl, active, action, disabled)) in [
                        (
                            "Anvil Anasayfa",
                            data.settings.homepage_url == crate::config::HOME_PAGE_URL,
                            Some(PopupAction::SetHomepage(crate::config::HOME_PAGE_URL.to_string())),
                            false,
                        ),
                        (
                            "Google",
                            data.settings.homepage_url == "https://www.google.com/",
                            Some(PopupAction::SetHomepage("https://www.google.com/".to_string())),
                            false,
                        ),
                        (
                            "Mevcut Sayfayı Yap",
                            false,
                            can_set_current.then_some(PopupAction::SetHomepageToCurrent),
                            !can_set_current,
                        ),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + idx as i32 * (bw3 + gap), y, bw3, s(30)),
                            action,
                            kind: RegionKind::PillButton {
                                label: lbl.to_string(),
                                active,
                                primary: false,
                                disabled,
                            },
                        });
                    }
                    y += s(46);

                    push_section(&mut pane_regions, &mut y, "YENİ SEKME");
                    let bw2 = (pw - gap) / 2;
                    for (idx, (beh, lbl)) in [
                        (NewTabBehavior::AnvilHome, "Anvil Anasayfa"),
                        (NewTabBehavior::SameAsHomepage, "Anasayfa"),
                        (NewTabBehavior::Google, "Google"),
                        (NewTabBehavior::Blank, "Boş Sayfa"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let col = (idx % 2) as i32;
                        let row = (idx / 2) as i32;
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + col * (bw2 + gap), y + row * s(36), bw2, s(30)),
                            action: Some(PopupAction::SetNewTabBehavior(beh)),
                            kind: RegionKind::PillButton {
                                label: lbl.to_string(),
                                active: data.settings.new_tab_behavior == beh,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(82);

                    push_section(&mut pane_regions, &mut y, "ARAMA MOTORU");
                    let chip_gap = s(6);
                    let bw4 = (pw - 3 * chip_gap) / 4;
                    for (idx, eng) in [
                        SearchEngine::Google,
                        SearchEngine::DuckDuckGo,
                        SearchEngine::Brave,
                        SearchEngine::Bing,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + idx as i32 * (bw4 + chip_gap), y, bw4, s(30)),
                            action: Some(PopupAction::SetSearchEngine(eng)),
                            kind: RegionKind::PillButton {
                                label: eng.name().to_string(),
                                active: data.settings.search_engine == eng,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(46);

                    push_section(&mut pane_regions, &mut y, "VARSAYILAN YAKINLAŞTIRMA");
                    let z_gap = s(6);
                    let zw = (pw - 5 * z_gap) / 6;
                    for (idx, pct) in [80u16, 90, 100, 110, 125, 150].into_iter().enumerate() {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + idx as i32 * (zw + z_gap), y, zw, s(30)),
                            action: Some(PopupAction::SetDefaultZoomPercent(pct)),
                            kind: RegionKind::PillButton {
                                label: format!("%{pct}"),
                                active: data.settings.default_zoom_percent == pct,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(40);
                }

                SettingsCategory::Appearance => {
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(24)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: "Görünüm".to_string(),
                            font_logical: 14,
                            bold: true,
                            mono: false,
                            muted: false,
                            align: TextAlign::Left,
                        },
                    });
                    y += s(34);

                    push_section(&mut pane_regions, &mut y, "TEMALAR");
                    let gap = s(8);
                    let tile_w = (pw - gap) / 2;
                    let tile_h = s(48);
                    for (idx, theme_tok) in all_themes().iter().enumerate() {
                        let col = (idx % 2) as i32;
                        let row = (idx / 2) as i32;
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(
                                px + col * (tile_w + gap),
                                y + row * (tile_h + gap),
                                tile_w,
                                tile_h,
                            ),
                            action: Some(PopupAction::SelectTheme(theme_tok.id)),
                            kind: RegionKind::ThemeTile {
                                theme_id: theme_tok.id,
                                label: theme_tok.name,
                                selected: theme_tok.id == data.settings.theme,
                            },
                        });
                    }
                    let theme_rows = all_themes().len().div_ceil(2) as i32;
                    y += theme_rows * (tile_h + gap) + s(10);

                    push_section(&mut pane_regions, &mut y, "SEKME KONUMU");
                    let bw2 = (pw - gap) / 2;
                    for (idx, (pos, lbl)) in [
                        (TabBarPosition::Left, "Sol Kenar"),
                        (TabBarPosition::Top, "Üst (Klasik)"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + idx as i32 * (bw2 + gap), y, bw2, s(32)),
                            action: Some(PopupAction::SetTabBarPosition(pos)),
                            kind: RegionKind::PillButton {
                                label: lbl.to_string(),
                                active: data.settings.tab_bar_position == pos,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(46);

                    push_section(&mut pane_regions, &mut y, "SOL KENAR MODU");
                    let is_expanded = data.settings.sidebar_expanded;
                    for (idx, (expanded, lbl)) in [(false, "İkon Rayı"), (true, "Geniş")]
                        .into_iter()
                        .enumerate()
                    {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + idx as i32 * (bw2 + gap), y, bw2, s(32)),
                            action: Some(PopupAction::SetSidebarExpanded(expanded)),
                            kind: RegionKind::PillButton {
                                label: lbl.to_string(),
                                active: is_expanded == expanded,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(46);

                    push_section(&mut pane_regions, &mut y, "ARAYÜZ ÖĞELERİ");
                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "Anasayfa Düğmesi",
                        data.settings.show_home_button,
                        PopupAction::ToggleShowHomeButton,
                    );
                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "RAM Göstergesi",
                        data.settings.show_ram_pill,
                        PopupAction::ToggleShowRamPill,
                    );
                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "Çalışma Alanları",
                        data.settings.show_workspaces,
                        PopupAction::ToggleShowWorkspaces,
                    );
                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "Sekme Hover Önizleme",
                        data.settings.hover_preview_enabled,
                        PopupAction::ToggleHoverPreview,
                    );
                }

                SettingsCategory::Passwords => {
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(24)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: "Şifreler ve Otomatik Doldurma".to_string(),
                            font_logical: 14,
                            bold: true,
                            mono: false,
                            muted: false,
                            align: TextAlign::Left,
                        },
                    });
                    y += s(34);

                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(36)),
                        action: (!data.is_private).then_some(PopupAction::ImportPasswordsCsv),
                        kind: RegionKind::PillButton {
                            label: "Google / Chrome CSV İçe Aktar".to_string(),
                            active: false,
                            primary: !data.is_private,
                            disabled: data.is_private,
                        },
                    });
                    y += s(42);
                    if let Some(ref status) = data.password_import_status {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px, y, pw, s(20)),
                            action: None,
                            kind: RegionKind::StaticLabel {
                                text: status.clone(),
                                font_logical: 10,
                                bold: false,
                                mono: false,
                                muted: true,
                                align: TextAlign::Left,
                            },
                        });
                        y += s(26);
                    }

                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "Otomatik Şifre Kaydetme (WebView2)",
                        data.settings.password_autosave_enabled,
                        PopupAction::TogglePasswordAutosave,
                    );
                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "Genel Form Otomatik Doldurma",
                        data.settings.general_autofill_enabled,
                        PopupAction::ToggleGeneralAutofill,
                    );
                    y += s(8);

                    let can_clear = !data.is_private && data.saved_password_count > 0;
                    let clear_armed = can_clear && data.confirm_clear_passwords;
                    let clear_w = if clear_armed { s(176) } else { s(128) };
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw - clear_w - s(8), s(26)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: format!("KAYITLI ŞİFRE KASASI ({})", data.saved_password_count),
                            font_logical: 9,
                            bold: true,
                            mono: false,
                            muted: true,
                            align: TextAlign::Left,
                        },
                    });
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px + pw - clear_w, y, clear_w, s(26)),
                        action: can_clear.then_some(PopupAction::ClearAllPasswords),
                        kind: RegionKind::PillButton {
                            label: if clear_armed {
                                "Emin misiniz? Tekrar Tıkla".to_string()
                            } else {
                                "Tüm Şifreleri Sil".to_string()
                            },
                            active: clear_armed,
                            primary: clear_armed,
                            disabled: !can_clear,
                        },
                    });
                    y += s(34);

                    if data.is_private {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px, y, pw, s(32)),
                            action: None,
                            kind: RegionKind::InfoBox {
                                text: "Gizli pencerede şifre kasası kullanılamaz.".to_string(),
                                mono: false,
                            },
                        });
                        y += s(40);
                    } else if data.saved_passwords.is_empty() {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px, y, pw, s(36)),
                            action: None,
                            kind: RegionKind::InfoBox {
                                text: "Henüz kayıtlı şifre yok. CSV dosyası ile içe aktarabilirsiniz.".to_string(),
                                mono: false,
                            },
                        });
                        y += s(44);
                    } else {
                        let row_h = s(46);
                        let del_sz = s(28);
                        for entry in data.saved_passwords.iter().take(MAX_SAVED_PASSWORD_ROWS) {
                            let site_label = if entry.site_name.trim().is_empty() {
                                entry.host.clone()
                            } else {
                                format!("{} ({})", entry.site_name, entry.host)
                            };
                            let user_label = if entry.username.trim().is_empty() {
                                "(Kullanıcı adı yok)".to_string()
                            } else {
                                entry.username.clone()
                            };
                            pane_regions.push(HitRegion {
                                clip: Some(pane_clip),
                                rect: Rect::new(px, y, pw - del_sz - s(6), row_h),
                                action: None,
                                kind: RegionKind::PasswordRow {
                                    site_name: site_label,
                                    username: user_label,
                                },
                            });
                            pane_regions.push(HitRegion {
                                clip: Some(pane_clip),
                                rect: Rect::new(
                                    px + pw - del_sz,
                                    y + (row_h - del_sz) / 2,
                                    del_sz,
                                    del_sz,
                                ),
                                action: Some(PopupAction::DeleteSavedPassword(entry.id)),
                                kind: RegionKind::IconButton {
                                    icon: IconId::Close,
                                },
                            });
                            y += row_h + s(6);
                        }
                    }
                }

                SettingsCategory::Performance => {
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(24)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: "Performans".to_string(),
                            font_logical: 14,
                            bold: true,
                            mono: false,
                            muted: false,
                            align: TextAlign::Left,
                        },
                    });
                    y += s(34);

                    push_section(&mut pane_regions, &mut y, "OTOMATİK SEKME UYUTMA");
                    let gap = s(6);
                    let bw5 = (pw - 4 * gap) / 5;
                    for (idx, (mins, lbl)) in [
                        (2u32, "2 dk"),
                        (5, "5 dk"),
                        (10, "10 dk"),
                        (30, "30 dk"),
                        (0, "Kapalı"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + idx as i32 * (bw5 + gap), y, bw5, s(32)),
                            action: Some(PopupAction::SetAutoSleepMinutes(mins)),
                            kind: RegionKind::PillButton {
                                label: lbl.to_string(),
                                active: data.settings.auto_sleep_minutes == mins,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(46);

                    push_section(&mut pane_regions, &mut y, "ÇALIŞMA ALANI GECİKMESİ");
                    let bw4 = (pw - 3 * gap) / 4;
                    for (idx, (secs, lbl)) in [
                        (5u32, "5 sn"),
                        (45, "45 sn"),
                        (120, "2 dk"),
                        (0, "Kapalı"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + idx as i32 * (bw4 + gap), y, bw4, s(32)),
                            action: Some(PopupAction::SetWorkspaceGraceSeconds(secs)),
                            kind: RegionKind::PillButton {
                                label: lbl.to_string(),
                                active: data.settings.workspace_grace_seconds == secs,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(48);

                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(36)),
                        action: Some(PopupAction::SleepBackgroundTabsNow),
                        kind: RegionKind::PillButton {
                            label: "Arka Plan Sekmelerini Şimdi Uyut".to_string(),
                            active: data.live_bg_tab_count > 0,
                            primary: true,
                            disabled: false,
                        },
                    });
                    y += s(42);
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(20)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: format!(
                                "Aktif: {} · Arka Plan: {} · Uykuda: {} · Bellek: {} MB",
                                data.active_tab_count,
                                data.live_bg_tab_count,
                                data.sleeping_tab_count,
                                data.ram_mb
                            ),
                            font_logical: 10,
                            bold: false,
                            mono: true,
                            muted: true,
                            align: TextAlign::Left,
                        },
                    });
                    y += s(32);

                    let can_protect_current = !data.is_private
                        && !data.current_domain.is_empty()
                        && !data
                            .settings
                            .never_sleep_domains
                            .contains(&data.current_domain);
                    let protect_w = s(120);
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw - protect_w - s(8), s(24)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: "ASLA UYUTULMAYACAK SİTELER".to_string(),
                            font_logical: 9,
                            bold: true,
                            mono: false,
                            muted: true,
                            align: TextAlign::Left,
                        },
                    });
                    if can_protect_current {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + pw - protect_w, y - s(2), protect_w, s(26)),
                            action: Some(PopupAction::AddNeverSleepDomain(
                                data.current_domain.clone(),
                            )),
                            kind: RegionKind::PillButton {
                                label: "Bu Siteyi Koru".to_string(),
                                active: true,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(32);

                    let dom_list: Vec<&String> = data
                        .settings
                        .never_sleep_domains
                        .iter()
                        .take(MAX_NEVER_SLEEP_CHIPS)
                        .collect();
                    if dom_list.is_empty() {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px, y, pw, s(32)),
                            action: None,
                            kind: RegionKind::InfoBox {
                                text: "Özel koruma listesi boş.".to_string(),
                                mono: false,
                            },
                        });
                        y += s(40);
                    } else {
                        let d_gap = s(8);
                        let d_w = (pw - d_gap) / 2;
                        let d_h = s(28);
                        for (idx, dom) in dom_list.iter().enumerate() {
                            let col = (idx % 2) as i32;
                            let row = (idx / 2) as i32;
                            pane_regions.push(HitRegion {
                                clip: Some(pane_clip),
                                rect: Rect::new(
                                    px + col * (d_w + d_gap),
                                    y + row * (d_h + d_gap),
                                    d_w,
                                    d_h,
                                ),
                                action: (!data.is_private)
                                    .then(|| PopupAction::RemoveNeverSleepDomain((*dom).clone())),
                                kind: RegionKind::Chip {
                                    label: (*dom).clone(),
                                    removable: !data.is_private,
                                },
                            });
                        }
                        y += dom_list.len().div_ceil(2) as i32 * (d_h + d_gap) + s(8);
                    }
                }

                SettingsCategory::Privacy => {
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(24)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: "Gizlilik".to_string(),
                            font_logical: 14,
                            bold: true,
                            mono: false,
                            muted: false,
                            align: TextAlign::Left,
                        },
                    });
                    y += s(34);

                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "Reklam Engelleyici",
                        data.adblock_enabled,
                        PopupAction::ToggleAdblockGlobal,
                    );
                    y += s(4);

                    let refresh_label = if data.adblock_refreshing {
                        "Güncelleniyor..."
                    } else {
                        "Filtre Listelerini Güncelle"
                    };
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(34)),
                        action: (!data.adblock_refreshing)
                            .then_some(PopupAction::RefreshAdblockLists),
                        kind: RegionKind::PillButton {
                            label: refresh_label.to_string(),
                            active: false,
                            primary: true,
                            disabled: data.adblock_refreshing,
                        },
                    });
                    y += s(40);
                    if let Some(ref msg) = data.adblock_refresh_status {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px, y, pw, s(20)),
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
                        y += s(26);
                    }

                    push_section(&mut pane_regions, &mut y, "DURAKLATILAN SİTELER");
                    let paused: Vec<&String> = data
                        .settings
                        .adblock_paused_domains
                        .iter()
                        .take(MAX_NEVER_SLEEP_CHIPS)
                        .collect();
                    if paused.is_empty() {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px, y, pw, s(32)),
                            action: None,
                            kind: RegionKind::InfoBox {
                                text: "Duraklatılan site yok.".to_string(),
                                mono: false,
                            },
                        });
                        y += s(44);
                    } else {
                        let d_gap = s(8);
                        let d_w = (pw - d_gap) / 2;
                        let d_h = s(28);
                        for (idx, dom) in paused.iter().enumerate() {
                            let col = (idx % 2) as i32;
                            let row = (idx / 2) as i32;
                            pane_regions.push(HitRegion {
                                clip: Some(pane_clip),
                                rect: Rect::new(
                                    px + col * (d_w + d_gap),
                                    y + row * (d_h + d_gap),
                                    d_w,
                                    d_h,
                                ),
                                action: Some(PopupAction::RemoveAdblockPausedDomain(
                                    (*dom).clone(),
                                )),
                                kind: RegionKind::Chip {
                                    label: (*dom).clone(),
                                    removable: true,
                                },
                            });
                        }
                        y += paused.len().div_ceil(2) as i32 * (d_h + d_gap) + s(12);
                    }

                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "Çıkışta Geçmişi Temizle",
                        data.settings.clear_history_on_exit,
                        PopupAction::ToggleClearHistoryOnExit,
                    );
                    y += s(8);

                    push_section(&mut pane_regions, &mut y, "VERİ TEMİZLEME");
                    let gap = s(8);
                    let bw2 = (pw - gap) / 2;
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, bw2, s(34)),
                        action: (!data.is_private).then_some(PopupAction::ClearHistoryNow),
                        kind: RegionKind::PillButton {
                            label: "Tarama Geçmişini Sil".to_string(),
                            active: false,
                            primary: false,
                            disabled: data.is_private,
                        },
                    });
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px + bw2 + gap, y, bw2, s(34)),
                        action: (!data.is_private).then_some(PopupAction::ClearPreviewCacheNow),
                        kind: RegionKind::PillButton {
                            label: "Önizleme Önbelleğini Sil".to_string(),
                            active: false,
                            primary: false,
                            disabled: data.is_private,
                        },
                    });
                    y += s(42);
                    if let Some(ref msg) = data.privacy_status {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px, y, pw, s(20)),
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
                        y += s(26);
                    }
                }

                SettingsCategory::Updates => {
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(24)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: "İndirme & Güncelleme".to_string(),
                            font_logical: 14,
                            bold: true,
                            mono: false,
                            muted: false,
                            align: TextAlign::Left,
                        },
                    });
                    y += s(34);

                    push_section(&mut pane_regions, &mut y, "İNDİRME KLASÖRÜ");
                    let dl_text = data
                        .settings
                        .download_dir
                        .clone()
                        .unwrap_or_else(|| "Varsayılan (İndirilenler)".to_string());
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(34)),
                        action: None,
                        kind: RegionKind::InfoBox {
                            text: dl_text,
                            mono: data.settings.download_dir.is_some(),
                        },
                    });
                    y += s(42);
                    let gap = s(8);
                    let bw2 = (pw - gap) / 2;
                    let has_custom_dir = data.settings.download_dir.is_some();
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, bw2, s(32)),
                        action: Some(PopupAction::PickDownloadDir),
                        kind: RegionKind::PillButton {
                            label: "Klasör Seç".to_string(),
                            active: false,
                            primary: true,
                            disabled: false,
                        },
                    });
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px + bw2 + gap, y, bw2, s(32)),
                        action: has_custom_dir.then_some(PopupAction::ResetDownloadDir),
                        kind: RegionKind::PillButton {
                            label: "Sıfırla".to_string(),
                            active: false,
                            primary: false,
                            disabled: !has_custom_dir,
                        },
                    });
                    y += s(48);

                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "Açılışta Otomatik Güncelleme Denetimi",
                        data.settings.auto_check_updates,
                        PopupAction::ToggleAutoCheckUpdates,
                    );
                    y += s(10);

                    push_section(
                        &mut pane_regions,
                        &mut y,
                        &format!("GITHUB RELEASES SÜRÜM (v{})", crate::updater::CURRENT_VERSION),
                    );
                    let btn_w = if data.update_available_version.is_some() {
                        s(128)
                    } else {
                        s(108)
                    };
                    let status_w = (pw - btn_w - s(10)).max(80);
                    let status_text = if data.update_status_text.is_empty() {
                        format!("Sürüm v{}", crate::updater::CURRENT_VERSION)
                    } else {
                        data.update_status_text.clone()
                    };
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, status_w, s(34)),
                        action: None,
                        kind: RegionKind::InfoBox {
                            text: status_text,
                            mono: false,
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
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px + pw - btn_w, y, btn_w, s(34)),
                        action: btn_action,
                        kind: RegionKind::PillButton {
                            label: btn_label,
                            active: data.update_available_version.is_some() && !data.update_busy,
                            primary: btn_primary,
                            disabled: data.update_busy,
                        },
                    });
                    y += s(44);
                }
            }

            let content_total_h = (y + s(16)) - pane_clip.y;
            let calc_max = (content_total_h - pane_clip.h).max(0);
            let clamped = scroll_offset.clamp(0, calc_max);
            for r in &mut pane_regions {
                r.rect.y -= clamped;
            }
            regions.extend(pane_regions);
            max_scroll = calc_max;
            content_clip = Some(pane_clip);
        }

        PopupKind::PasswordsPopover => {
            let mut y = s(12);
            let close_sz = s(24);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w - close_sz - s(6), s(22)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "Kayıtlı Şifreler".to_string(),
                    font_logical: 13,
                    bold: true,
                    mono: false,
                    muted: false,
                    align: TextAlign::Left,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + inner_w - close_sz, y, close_sz, close_sz),
                action: Some(PopupAction::Dismiss),
                kind: RegionKind::IconButton {
                    icon: IconId::Close,
                },
            });
            y += s(22);

            let host_text = if data.current_domain.is_empty() {
                "Sistem sayfası".to_string()
            } else {
                data.current_domain.clone()
            };
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, s(18)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: host_text,
                    font_logical: 10,
                    bold: false,
                    mono: !data.current_domain.is_empty(),
                    muted: true,
                    align: TextAlign::Left,
                },
            });
            y += s(22);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += s(10);

            if data.matching_passwords.is_empty() {
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y + s(6), inner_w, s(26)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: "Bu site için kayıtlı şifre yok".to_string(),
                        font_logical: 11,
                        bold: false,
                        mono: false,
                        muted: true,
                        align: TextAlign::Center,
                    },
                });
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y + s(44), inner_w, s(34)),
                    action: (!data.is_private).then_some(PopupAction::ImportPasswordsCsv),
                    kind: RegionKind::PillButton {
                        label: "Google / Chrome CSV İçe Aktar".to_string(),
                        active: false,
                        primary: !data.is_private,
                        disabled: data.is_private,
                    },
                });
            } else {
                let card_h = s(76);
                let gap = s(8);
                let btn_h = s(26);
                let btn_w = (inner_w - s(24)) / 2;
                for item in data.matching_passwords.iter().take(MAX_MATCHING_PASSWORD_ROWS) {
                    if y + card_h > height - s(4) {
                        break;
                    }
                    let uname = if item.username.trim().is_empty() {
                        "(Kullanıcı adı yok)".to_string()
                    } else {
                        item.username.clone()
                    };
                    regions.push(HitRegion {
                        clip: None,
                        rect: Rect::new(pad, y, inner_w, card_h),
                        action: None,
                        kind: RegionKind::PasswordCard {
                            site_name: if item.site_name.trim().is_empty() {
                                item.host.clone()
                            } else {
                                item.site_name.clone()
                            },
                            username: uname,
                        },
                    });
                    let by = y + card_h - btn_h - s(8);
                    regions.push(HitRegion {
                        clip: None,
                        rect: Rect::new(pad + s(8), by, btn_w, btn_h),
                        action: Some(PopupAction::AutofillPassword(item.id)),
                        kind: RegionKind::PillButton {
                            label: "Doldur".to_string(),
                            active: true,
                            primary: true,
                            disabled: false,
                        },
                    });
                    regions.push(HitRegion {
                        clip: None,
                        rect: Rect::new(pad + s(16) + btn_w, by, inner_w - s(24) - btn_w, btn_h),
                        action: Some(PopupAction::CopyPassword(item.id)),
                        kind: RegionKind::PillButton {
                            label: "Kopyala".to_string(),
                            active: false,
                            primary: false,
                            disabled: false,
                        },
                    });
                    y += card_h + gap;
                }
            }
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
                clip: None,
                    rect: Rect::new(x, y, tw, s(26)),
                    action: Some(PopupAction::OpenLibrary(tab)),
                    kind: RegionKind::TabHeader {
                        label: label.to_string(),
                        active: tab == *active_tab,
                    },
                });
            }
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + inner_w - close_sz, y + s(1), close_sz, close_sz),
                action: Some(PopupAction::Dismiss),
                kind: RegionKind::IconButton {
                    icon: IconId::Close,
                },
            });
            y += s(34);

            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += s(6);

            if data.is_private {
                regions.push(HitRegion {
                clip: None,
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

            let footer_h = s(34);
            let list_bottom = height - footer_h - s(6);
            let row_h = s(40);
            match active_tab {
                LibraryTab::Bookmarks => {
                    if data.bookmarks.is_empty() {
                        regions.push(HitRegion {
                clip: None,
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
                            if y + row_h > list_bottom {
                                break;
                            }
                            let rm_sz = s(22);
                            let subtitle = extract_domain(&bm.url).unwrap_or_else(|| bm.url.clone());
                            regions.push(HitRegion {
                clip: None,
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
                clip: None,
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
                clip: None,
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
                            if y + row_h > list_bottom {
                                break;
                            }
                            let subtitle =
                                extract_domain(&item.url).unwrap_or_else(|| item.url.clone());
                            regions.push(HitRegion {
                clip: None,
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
                clip: None,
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
                            if y + row_h > list_bottom {
                                break;
                            }
                            let status_tr = match dl.status.as_str() {
                                "in_progress" => "İndiriliyor",
                                "completed" => "Tamamlandı",
                                "interrupted" => "Kesildi",
                                other => other,
                            };
                            regions.push(HitRegion {
                clip: None,
                                rect: Rect::new(s(8), y, width - s(16), row_h),
                                action: None,
                                kind: RegionKind::ListRow {
                                    icon: IconId::Download,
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
            let (full_label, full_url) = match active_tab {
                LibraryTab::Bookmarks => ("Anasayfa & Yer İmlerini Aç", crate::config::HOME_PAGE_URL),
                LibraryTab::History => ("Tüm Geçmişi Aç", crate::config::HISTORY_PAGE_URL),
                LibraryTab::Downloads => ("Tüm İndirmeleri Aç", crate::config::DOWNLOADS_PAGE_URL),
            };
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, height - footer_h - s(4), inner_w, s(28)),
                action: Some(PopupAction::Navigate(full_url.to_string())),
                kind: RegionKind::PillButton {
                    label: full_label.to_string(),
                    active: false,
                    primary: false,
                    disabled: false,
                },
            });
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
                clip: None,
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

        PopupKind::CommandPalette => {
            let hdr_h = s(52);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(s(10), s(10), width - s(20), s(34)),
                action: None,
                kind: RegionKind::InfoBox {
                    text: String::new(),
                    mono: false,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(s(14), s(15), s(20), s(24)),
                action: None,
                kind: RegionKind::IconButton { icon: IconId::Bolt },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(0, hdr_h, width, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            let list_clip = Rect::new(0, hdr_h + 1, width, (height - hdr_h - 1).max(1));
            content_clip = Some(list_clip);
            let mut y = hdr_h + s(6);
            let row_h = s(42);
            if data.command_palette_items.is_empty() {
                regions.push(HitRegion {
                    clip: Some(list_clip),
                    rect: Rect::new(pad, y + s(4), inner_w, s(32)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: "Eşleşen komut veya sekme bulunamadı.".to_string(),
                        font_logical: 11,
                        bold: false,
                        mono: false,
                        muted: true,
                        align: TextAlign::Center,
                    },
                });
            } else {
                let mut list_regions = Vec::with_capacity(data.command_palette_items.len());
                for item in &data.command_palette_items {
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(s(6), y, width - s(12), row_h),
                        action: Some(item.action.clone()),
                        kind: RegionKind::ListRow {
                            icon: item.icon,
                            title: item.title.clone(),
                            subtitle: item.subtitle.clone(),
                            badge: item.badge.clone(),
                        },
                    });
                    y += row_h;
                }
                let total_h = (y + s(6)) - list_clip.y;
                let calc_max = (total_h - list_clip.h).max(0);
                let clamped = scroll_offset.clamp(0, calc_max);
                for r in &mut list_regions {
                    r.rect.y -= clamped;
                }
                regions.extend(list_regions);
                max_scroll = calc_max;
            }
        }

        PopupKind::TabContextMenu(tab_id) => {
            let tid = *tab_id;
            let mut y = s(8);
            let row_h = s(30);
            let push_ctx = |regions: &mut Vec<HitRegion>,
                            y: &mut i32,
                            icon: IconId,
                            label: &str,
                            shortcut: &str,
                            action: Option<PopupAction>,
                            danger: bool| {
                let disabled = action.is_none();
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(s(6), *y, width - s(12), row_h),
                    action,
                    kind: RegionKind::MenuRow {
                        icon,
                        label: label.to_string(),
                        shortcut: shortcut.to_string(),
                        disabled,
                        danger,
                    },
                });
                *y += row_h;
            };

            let mute_label = if data.target_muted {
                "Sesi Aç"
            } else {
                "Sustur"
            };
            push_ctx(
                &mut regions,
                &mut y,
                if data.target_muted {
                    IconId::Audio
                } else {
                    IconId::Mute
                },
                mute_label,
                if data.target_is_focused { "Ctrl+M" } else { "" },
                Some(PopupAction::ToggleMuteTab(tid)),
                false,
            );
            push_ctx(
                &mut regions,
                &mut y,
                IconId::Reload,
                "Yenile",
                if data.target_is_focused { "Ctrl+R" } else { "" },
                Some(PopupAction::ReloadTab(tid)),
                false,
            );
            push_ctx(
                &mut regions,
                &mut y,
                IconId::Globe,
                "URL Kopyala",
                "",
                Some(PopupAction::CopyTabUrl(tid)),
                false,
            );
            push_ctx(
                &mut regions,
                &mut y,
                IconId::Plus,
                "Yer İmine Ekle",
                if data.target_is_focused { "Ctrl+D" } else { "" },
                (!data.is_private).then_some(PopupAction::BookmarkTab(tid)),
                false,
            );
            push_ctx(
                &mut regions,
                &mut y,
                IconId::Split,
                "Çoğalt",
                "",
                Some(PopupAction::DuplicateTab(tid)),
                false,
            );

            let pin_label = if data.target_tab_pinned {
                "Korumayı Kaldır"
            } else {
                "Sabitle"
            };
            push_ctx(
                &mut regions,
                &mut y,
                IconId::Pin,
                pin_label,
                "",
                Some(PopupAction::TogglePinTab(tid)),
                false,
            );
            push_ctx(
                &mut regions,
                &mut y,
                IconId::Sleep,
                "Şimdi Uyut",
                "",
                data.target_tab_can_sleep
                    .then_some(PopupAction::SleepTabNow(tid)),
                false,
            );
            push_ctx(
                &mut regions,
                &mut y,
                IconId::Split,
                "Yan Yana Aç",
                "",
                data.target_tab_can_split
                    .then_some(PopupAction::OpenTabInSplit(tid)),
                false,
            );

            let others: Vec<&(WorkspaceId, String, String)> = data
                .workspaces
                .iter()
                .filter(|(id, _, _)| *id != data.active_workspace_id)
                .collect();
            if !others.is_empty() {
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y + s(4), inner_w, 1),
                    action: None,
                    kind: RegionKind::Divider,
                });
                y += s(10);
                regions.push(HitRegion {
                    clip: None,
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
                        clip: None,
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
                clip: None,
                rect: Rect::new(pad, y + s(4), inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += s(10);

            push_ctx(
                &mut regions,
                &mut y,
                IconId::Close,
                "Sağdakileri Kapat",
                "",
                data.target_has_right_tabs
                    .then_some(PopupAction::CloseTabsToRight(tid)),
                false,
            );
            push_ctx(
                &mut regions,
                &mut y,
                IconId::Close,
                "Diğerlerini Kapat",
                "",
                data.target_has_other_tabs
                    .then_some(PopupAction::CloseOtherTabs(tid)),
                false,
            );
            push_ctx(
                &mut regions,
                &mut y,
                IconId::Reload,
                "Kapatılanı Geri Aç",
                "Ctrl+Shift+T",
                data.can_reopen_closed
                    .then_some(PopupAction::ReopenClosedTab),
                false,
            );

            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y + s(4), inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += s(10);

            push_ctx(
                &mut regions,
                &mut y,
                IconId::Close,
                "Kapat",
                if data.target_is_focused { "Ctrl+W" } else { "" },
                Some(PopupAction::CloseTab(tid)),
                true,
            );
        }

        PopupKind::FindBar => {}
    }

    (regions, max_scroll, content_clip)
}

#[allow(clippy::too_many_arguments)]
fn hit_test_region_index_scrolled(
    kind: &PopupKind,
    data: &PopoverData,
    width: i32,
    height: i32,
    dpi_scale: f32,
    scroll_offset: i32,
    x: i32,
    y: i32,
) -> Option<usize> {
    let (regions, _, _) =
        build_popover_regions_with_scroll(kind, data, width, height, dpi_scale, scroll_offset);
    regions
        .iter()
        .enumerate()
        .rev()
        .find(|(_, r)| {
            r.action.is_some()
                && r.clip.is_none_or(|c| c.contains(x, y))
                && r.rect.contains(x, y)
        })
        .map(|(idx, _)| idx)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn hit_test_popover_scrolled(
    kind: &PopupKind,
    data: &PopoverData,
    width: i32,
    height: i32,
    dpi_scale: f32,
    scroll_offset: i32,
    x: i32,
    y: i32,
) -> Option<PopupAction> {
    let (regions, _, _) =
        build_popover_regions_with_scroll(kind, data, width, height, dpi_scale, scroll_offset);
    regions
        .into_iter()
        .rev()
        .find(|r| {
            r.action.is_some()
                && r.clip.is_none_or(|c| c.contains(x, y))
                && r.rect.contains(x, y)
        })
        .and_then(|r| r.action)
}

fn draw_popover_glass_frame(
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
    let max_alpha = if !theme.is_dark {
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
    let full = Rect::new(0, 0, width as i32, height as i32);
    let mut pm = pixmap.as_mut();
    draw_popover_glass_frame(&mut pm, full, 7.0 * dpi, theme, pop_bg, pop_border);
    let tx = Rect::new(
        scale_px(8, dpi),
        0,
        (width as i32 - scale_px(16, dpi)).max(1),
        height as i32,
    );
    POPUP_RENDERER.with(|cell| {
        let mut renderer = cell.borrow_mut();
        renderer.draw_text_line(
            &mut pm,
            text,
            tx,
            10.5 * dpi,
            theme.fg,
            false,
            true,
            TextAlign::Center,
            tx,
        );
    });
    let mut out = vec![0u8; byte_len];
    copy_rgba_to_bgra(pixmap.data(), &mut out);
    out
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
    draw_popover_glass_frame(&mut pm, full, 10.0 * dpi, theme, pop_bg, pop_border);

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
    let radius = if matches!(kind, PopupKind::SettingsDrawer(_)) {
        12.0 * dpi
    } else {
        9.0 * dpi
    };
    let mut pm = pixmap.as_mut();
    draw_popover_glass_frame(&mut pm, full, radius, theme, pop_bg, pop_border);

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

    let mut clip_scratch: Option<tiny_skia::Pixmap> = content_clip
        .filter(|c| !c.is_empty())
        .and_then(|_| tiny_skia::Pixmap::new(width, height));

    POPUP_RENDERER.with(|cell| {
        let mut renderer = cell.borrow_mut();

        for (idx, reg) in regions.iter().enumerate() {
            let hovered = hovered_idx == Some(idx) && reg.action.is_some();
            let selected = selected_idx == Some(idx) && reg.action.is_some();
            let r = reg.rect;
            let eff_clip = reg.clip.unwrap_or(full);
            let visible_box = intersect_rect(r, eff_clip);
            if visible_box.is_empty() {
                continue;
            }
            let needs_offscreen_clip = reg.clip.is_some()
                && (r.x < eff_clip.x
                    || r.y < eff_clip.y
                    || r.right() > eff_clip.right()
                    || r.bottom() > eff_clip.bottom());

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
                        &mut renderer,
                        &reg.kind,
                        r,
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
                &mut renderer,
                &reg.kind,
                r,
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
    });

    if max_scroll > 0 {
        if let Some(clip) = content_clip {
            let track_w = scale_px(4, dpi).max(3);
            let track_pad = scale_px(6, dpi);
            let track_y = clip.y + track_pad;
            let track_h = (clip.h - 2 * track_pad).max(20);
            let track_x = clip.right() - scale_px(8, dpi);
            let total_h = clip.h + max_scroll;
            let thumb_h = ((clip.h as f32 / total_h.max(1) as f32) * track_h as f32)
                .round()
                .clamp(scale_px(28, dpi) as f32, track_h as f32) as i32;
            let travel = (track_h - thumb_h).max(0);
            let thumb_y = track_y + ((clamped_scroll as f32 / max_scroll as f32) * travel as f32).round() as i32;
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

    let mut out = vec![0u8; byte_len];
    copy_rgba_to_bgra(pixmap.data(), &mut out);
    out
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
fn draw_single_region(
    pm: &mut tiny_skia::PixmapMut<'_>,
    renderer: &mut ChromeRenderer,
    kind: &RegionKind,
    r: Rect,
    eff_clip: Rect,
    hovered: bool,
    selected: bool,
    dpi: f32,
    ctrl_r: f32,
    theme: &ThemeTokens,
    _pop_bg: Color,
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

            draw_rounded_rect(pm, pv, 5.0 * dpi, Some(t_bg), Some((t_border, 1.0)));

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
            fill_rect(pm, rail_r, t_surf);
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
            draw_rounded_rect(pm, url_r, url_h as f32 * 0.5, Some(t_input), Some((t_border, 0.5)));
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
                1.0,
                Some(tok.accent),
                None,
            );
            draw_rounded_rect(
                pm,
                Rect::new(rail_r.x + 5, rail_r.y + scale_px(5, dpi), (rail_r.w - 7).max(2), scale_px(4, dpi).max(3)),
                1.5,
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
            draw_rounded_rect(pm, pv, 5.0 * dpi, None, Some((t_border, 1.0)));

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

            let name_x = pv.right() + scale_px(9, dpi);
            let name_w = (r.right() - scale_px(8, dpi) - check_space - name_x).max(1);
            let name_r = Rect::new(name_x, r.y, name_w, r.h);
            renderer.draw_text_line(
                pm,
                label,
                name_r,
                10.6 * dpi,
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

    let full = Rect::new(0, 0, width as i32, height as i32);
    let mut pm = pixmap.as_mut();
    draw_popover_glass_frame(&mut pm, full, 8.0 * dpi, theme, pop_bg, pop_border);

    let (edit_r, counter_r, case_r, prev_r, next_r, close_r) =
        compute_find_bar_controls(width as i32, height as i32, dpi);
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

    let icon_sz = scale_px(13, dpi).max(10) as u32;
    POPUP_RENDERER.with(|cell| {
        let mut renderer = cell.borrow_mut();

        if !match_text.is_empty() {
            let fg = if match_text == "0/0" {
                Color::hex(0xEF4444)
            } else {
                theme.muted_fg
            };
            renderer.draw_text_line(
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
        renderer.draw_text_line(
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
            renderer.draw_icon(&mut pm, icon, icon_sz, tint, ix, iy, rect, 1.0);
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
    render_find_bar_bgra_ex(theme, dpi_scale, width, height, hovered_btn, false, "")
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
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWINDOWATTRIBUTE, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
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
        GetKeyState, SetActiveWindow, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
        VK_CONTROL, VK_MENU, VK_SHIFT,
    };
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GetForegroundWindow, GetWindowLongPtrW,
        GetWindowTextLengthW, GetWindowTextW, IsChild, IsWindow, IsWindowVisible, KillTimer,
        LoadCursorW, RegisterClassExW, SendMessageW, SetForegroundWindow,
        SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW,
        ShowWindow, CS_DROPSHADOW, GWLP_USERDATA, HTTRANSPARENT, HWND_TOP, IDC_ARROW, LWA_ALPHA,
        MA_NOACTIVATE, SET_WINDOW_POS_FLAGS, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW,
        SW_HIDE, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_CHAR, WM_COMMAND, WM_CTLCOLOREDIT,
        WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL,
        WM_NCDESTROY, WM_NCHITTEST, WM_PAINT, WM_SETFONT, WM_TIMER, WNDCLASSEXW, WS_CHILD,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
    };
    use windows_core::{w, HSTRING, PCWSTR};

    use crate::theme::{theme_by_id, Color, ThemeId, ThemeTokens};
    use crate::ui::layout::{scale_px, Rect};

    use super::{
        build_popover_regions_with_scroll, compute_anchored_popup_rect, compute_find_bar_controls,
        compute_find_bar_edit_rect, compute_hover_preview_rect_at, compute_palette_edit_rect,
        compute_tooltip_rect, find_bar_size, hit_test_popover_scrolled,
        hit_test_region_index_scrolled, popover_preferred_size, render_find_bar_bgra_ex,
        render_hover_preview_card, render_popover_bgra_scrolled_sel, render_tooltip_bgra,
        tooltip_preferred_size, HoverPreviewData, PopoverData, PopupAction, PopupKind,
        DWM_BORDER_COLOR_ATTR,
    };

    const HOVER_CLASS_NAME: PCWSTR = w!("AnvilBrowserHoverPreview");
    const POPOVER_CLASS_NAME: PCWSTR = w!("AnvilBrowserPopover");
    const FIND_CLASS_NAME: PCWSTR = w!("AnvilBrowserFindBar");
    const FIND_EDIT_CTRL_ID: usize = 2001;
    const FIND_EDIT_SUBCLASS_ID: usize = 2;
    const PALETTE_EDIT_CTRL_ID: usize = 2002;
    const PALETTE_EDIT_SUBCLASS_ID: usize = 3;
    const TIMER_ID_POPUP_ANIM: usize = 10;
    const POPUP_ANIM_FRAME_MS: u32 = 16;
    const POPUP_ANIM_DURATION_MS: u64 = 135;
    const POPUP_START_ALPHA: u8 = 20;

    #[derive(Debug, Clone, Copy)]
    struct PopupRevealAnim {
        start_time: Instant,
        duration_ms: u64,
        target_rect: Rect,
        slide_y: i32,
        active: bool,
    }

    impl PopupRevealAnim {
        fn inactive() -> Self {
            Self {
                start_time: Instant::now(),
                duration_ms: POPUP_ANIM_DURATION_MS,
                target_rect: Rect::ZERO,
                slide_y: 0,
                active: false,
            }
        }

        fn begin(&mut self, target_rect: Rect, slide_y: i32) {
            self.start_time = Instant::now();
            self.duration_ms = POPUP_ANIM_DURATION_MS;
            self.target_rect = target_rect;
            self.slide_y = slide_y;
            self.active = true;
        }

        fn cancel(&mut self) {
            self.active = false;
        }

        /// Returns `Some((alpha, rect, finished))` when an animation step should be applied.
        fn step(&mut self) -> Option<(u8, Rect, bool)> {
            if !self.active {
                return None;
            }
            let elapsed_ms = self.start_time.elapsed().as_secs_f32() * 1000.0;
            let progress = (elapsed_ms / (self.duration_ms.max(1) as f32)).clamp(0.0, 1.0);
            if progress >= 1.0 {
                self.active = false;
                Some((255, self.target_rect, true))
            } else {
                let eased = crate::ui::anim::ease_out_cubic(progress);
                let span = (255 - POPUP_START_ALPHA) as f32;
                let alpha = (POPUP_START_ALPHA as f32 + span * eased)
                    .round()
                    .clamp(POPUP_START_ALPHA as f32, 255.0) as u8;
                let y_off = ((self.slide_y as f32) * (1.0 - eased)).round() as i32;
                let r = Rect::new(
                    self.target_rect.x,
                    self.target_rect.y + y_off,
                    self.target_rect.w,
                    self.target_rect.h,
                );
                Some((alpha, r, false))
            }
        }
    }

    fn apply_reveal_start(
        hwnd: HWND,
        insert_after: Option<HWND>,
        target: Rect,
        slide_y: i32,
        swp_flags: SET_WINDOW_POS_FLAGS,
    ) {
        unsafe {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), POPUP_START_ALPHA, LWA_ALPHA);
            let _ = SetWindowPos(
                hwnd,
                insert_after,
                target.x,
                target.y + slide_y,
                target.w,
                target.h,
                swp_flags,
            );
            let _ = SetTimer(Some(hwnd), TIMER_ID_POPUP_ANIM, POPUP_ANIM_FRAME_MS, None);
        }
    }

    fn apply_reveal_step(hwnd: HWND, step: Option<(u8, Rect, bool)>) {
        let Some((alpha, rect, finished)) = step else {
            unsafe {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
                let _ = KillTimer(Some(hwnd), TIMER_ID_POPUP_ANIM);
            }
            return;
        };
        unsafe {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
            let _ = SetWindowPos(
                hwnd,
                None,
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            if finished {
                let _ = KillTimer(Some(hwnd), TIMER_ID_POPUP_ANIM);
            }
        }
    }

    fn stop_reveal_timer(hwnd: HWND) {
        unsafe {
            let _ = KillTimer(Some(hwnd), TIMER_ID_POPUP_ANIM);
        }
    }

    const EM_GETSEL: u32 = 0x00B0;
    const EM_SETSEL: u32 = 0x00B1;
    const EM_REPLACESEL: u32 = 0x00C2;
    const EN_CHANGE: u32 = 0x0300;
    const ES_AUTOHSCROLL: u32 = 0x0080;
    const ES_LEFT: u32 = 0x0000;

    fn delete_prev_word_in_edit(hwnd: HWND) {
        let mut start: u32 = 0;
        let mut end: u32 = 0;
        unsafe {
            let _ = SendMessageW(
                hwnd,
                EM_GETSEL,
                Some(WPARAM(&mut start as *mut u32 as usize)),
                Some(LPARAM(&mut end as *mut u32 as isize)),
            );
        }
        let text = read_hwnd_text(hwnd);
        let units: Vec<u16> = text.encode_utf16().collect();
        let s_idx = (start as usize).min(units.len());
        let e_idx = (end as usize).min(units.len());
        let del_from = if s_idx != e_idx {
            s_idx.min(e_idx)
        } else {
            let mut i = s_idx;
            let is_ws = |u: u16| char::from_u32(u as u32).is_some_and(char::is_whitespace);
            let is_sep = |u: u16| {
                char::from_u32(u as u32)
                    .is_some_and(|c| !c.is_alphanumeric() && c != '_' && !c.is_whitespace())
            };
            while i > 0 && is_ws(units[i - 1]) {
                i -= 1;
            }
            if i > 0 && is_sep(units[i - 1]) {
                while i > 0 && is_sep(units[i - 1]) {
                    i -= 1;
                }
            } else {
                while i > 0 && !is_ws(units[i - 1]) && !is_sep(units[i - 1]) {
                    i -= 1;
                }
            }
            i
        };
        let del_to = s_idx.max(e_idx);
        let empty = HSTRING::from("");
        unsafe {
            let _ = SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(del_from)), Some(LPARAM(del_to as isize)));
            let _ = SendMessageW(
                hwnd,
                EM_REPLACESEL,
                Some(WPARAM(1)),
                Some(LPARAM(empty.as_ptr() as isize)),
            );
        }
    }

    struct HoverState {
        bgra: Vec<u8>,
        width: u32,
        height: u32,
        anim: PopupRevealAnim,
    }

    struct PopoverState {
        owner_hwnd: HWND,
        palette_edit_hwnd: HWND,
        palette_edit_style: FindEditStyle,
        palette_suppress_en_change: bool,
        kind: Option<PopupKind>,
        data: Option<PopoverData>,
        anchor_rect: Rect,
        theme_id: ThemeId,
        dpi_scale: f32,
        width: u32,
        height: u32,
        hovered_idx: Option<usize>,
        selected_idx: Option<usize>,
        scroll_offset: i32,
        max_scroll: i32,
        wheel_accum: i32,
        tracking_leave: bool,
        opened_at: Option<Instant>,
        reasserted_focus: bool,
        bgra: Vec<u8>,
        anim: PopupRevealAnim,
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
        case_sensitive: bool,
        match_current: usize,
        match_total: usize,
        last_query_nonempty: bool,
        tracking_leave: bool,
        suppress_en_change: bool,
        bgra: Vec<u8>,
        anim: PopupRevealAnim,
        action_tx: Sender<PopupAction>,
        wake_ui: Arc<dyn Fn() + Send + Sync>,
    }

    impl FindBarState {
        fn match_text(&self) -> String {
            if !self.last_query_nonempty {
                String::new()
            } else if self.match_total == 0 {
                "0/0".to_string()
            } else {
                format!("{}/{}", self.match_current.min(self.match_total), self.match_total)
            }
        }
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
            initial_theme: ThemeId,
            action_tx: Sender<PopupAction>,
            wake_ui: Arc<dyn Fn() + Send + Sync>,
        ) -> Result<Self, String> {
            let hmod = unsafe { GetModuleHandleW(None) }
                .map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
            let hinst = HINSTANCE(hmod.0);
            let owner = HWND(owner_hwnd as *mut _);

            register_popup_class(HOVER_CLASS_NAME, hinst, hover_wnd_proc, false);
            register_popup_class(POPOVER_CLASS_NAME, hinst, popover_wnd_proc, false);
            register_popup_class(FIND_CLASS_NAME, hinst, find_wnd_proc, false);

            let hover_hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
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
                    WS_EX_TOOLWINDOW | WS_EX_LAYERED,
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
                    WS_EX_TOOLWINDOW | WS_EX_LAYERED,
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

            let palette_edit = unsafe {
                CreateWindowExW(
                    windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(0),
                    w!("EDIT"),
                    w!(""),
                    WS_CHILD
                        | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                            ES_LEFT | ES_AUTOHSCROLL,
                        ),
                    36,
                    14,
                    480,
                    26,
                    Some(popover_hwnd),
                    Some(windows::Win32::UI::WindowsAndMessaging::HMENU(
                        PALETTE_EDIT_CTRL_ID as *mut _,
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
                format!("CreateWindowExW palette EDIT failed: {e}")
            })?;

            let _ = unsafe {
                SetWindowSubclass(
                    palette_edit,
                    Some(palette_edit_subclass_proc),
                    PALETTE_EDIT_SUBCLASS_ID,
                    popover_hwnd.0 as usize,
                )
            };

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
                anim: PopupRevealAnim::inactive(),
            }));
            let popover_state = Box::new(RefCell::new(PopoverState {
                owner_hwnd: owner,
                palette_edit_hwnd: palette_edit,
                palette_edit_style: FindEditStyle::new(),
                palette_suppress_en_change: false,
                kind: None,
                data: None,
                anchor_rect: Rect::ZERO,
                theme_id: initial_theme,
                dpi_scale: 1.0,
                width: 0,
                height: 0,
                hovered_idx: None,
                selected_idx: None,
                scroll_offset: 0,
                max_scroll: 0,
                wheel_accum: 0,
                tracking_leave: false,
                opened_at: None,
                reasserted_focus: false,
                bgra: Vec::new(),
                anim: PopupRevealAnim::inactive(),
                action_tx: action_tx.clone(),
                wake_ui: Arc::clone(&wake_ui),
                open_flag: Rc::clone(&popover_open_flag),
                last_deactivated: Rc::clone(&last_deactivated),
            }));
            let find_state = Box::new(RefCell::new(FindBarState {
                edit_hwnd: find_edit,
                edit_style: FindEditStyle::new(),
                theme_id: initial_theme,
                dpi_scale: 1.0,
                width: 0,
                height: 0,
                hovered_btn: None,
                case_sensitive: false,
                match_current: 0,
                match_total: 0,
                last_query_nonempty: false,
                tracking_leave: false,
                suppress_en_change: false,
                bgra: Vec::new(),
                anim: PopupRevealAnim::inactive(),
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
                let _ = SetLayeredWindowAttributes(hover_hwnd, COLORREF(0), 255, LWA_ALPHA);
                let _ = SetLayeredWindowAttributes(popover_hwnd, COLORREF(0), 255, LWA_ALPHA);
                let _ = SetLayeredWindowAttributes(find_hwnd, COLORREF(0), 255, LWA_ALPHA);
            }

            let init_tok = theme_by_id(initial_theme);
            apply_popup_dwm(hover_hwnd, init_tok);
            apply_popup_dwm(popover_hwnd, init_tok);
            apply_popup_dwm(find_hwnd, init_tok);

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

        pub fn show_hover_preview_at(
            &self,
            screen_rect: Rect,
            data: HoverPreviewData,
            theme: &ThemeTokens,
            dpi_scale: f32,
            below_anchor: bool,
        ) {
            if self.destroyed.get() {
                return;
            }
            let mon = monitor_work_bounds(screen_rect);
            let target = compute_hover_preview_rect_at(screen_rect, mon, dpi_scale, below_anchor);
            let w = target.w.max(1) as u32;
            let h = target.h.max(1) as u32;
            let bgra = render_hover_preview_card(&data, theme, dpi_scale, w, h);

            let was_visible = self.hover_visible_flag.get();
            let slide_y = scale_px(5, dpi_scale);
            let anim_active = with_state::<HoverState, _>(self.hover_hwnd, |st| {
                st.bgra = bgra;
                st.width = w;
                st.height = h;
                if !was_visible {
                    st.anim.begin(target, slide_y);
                } else if st.anim.active {
                    st.anim.target_rect = target;
                }
                st.anim.active
            })
            .unwrap_or(false);
            apply_popup_dwm(self.hover_hwnd, theme);
            if !was_visible {
                apply_reveal_start(
                    self.hover_hwnd,
                    None,
                    target,
                    slide_y,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else if !anim_active {
                unsafe {
                    let _ = SetLayeredWindowAttributes(self.hover_hwnd, COLORREF(0), 255, LWA_ALPHA);
                    let _ = SetWindowPos(
                        self.hover_hwnd,
                        None,
                        target.x,
                        target.y,
                        target.w,
                        target.h,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
            unsafe {
                let _ = InvalidateRect(Some(self.hover_hwnd), None, false);
            }
            self.hover_visible_flag.set(true);
        }

        pub fn show_hover_preview(
            &self,
            screen_rect: Rect,
            data: HoverPreviewData,
            theme: &ThemeTokens,
            dpi_scale: f32,
        ) {
            self.show_hover_preview_at(screen_rect, data, theme, dpi_scale, false);
        }

        pub fn show_tooltip(
            &self,
            screen_rect: Rect,
            text: &str,
            theme: &ThemeTokens,
            dpi_scale: f32,
        ) {
            if self.destroyed.get() || text.trim().is_empty() {
                return;
            }
            let (tw, th) = tooltip_preferred_size(text, dpi_scale);
            let mon = monitor_work_bounds(screen_rect);
            let target = compute_tooltip_rect(screen_rect, tw, th, mon);
            let w = target.w.max(1) as u32;
            let h = target.h.max(1) as u32;
            let bgra = render_tooltip_bgra(text, theme, dpi_scale, w, h);
            let was_visible = self.hover_visible_flag.get();
            let slide_y = scale_px(5, dpi_scale);
            let anim_active = with_state::<HoverState, _>(self.hover_hwnd, |st| {
                st.bgra = bgra;
                st.width = w;
                st.height = h;
                if !was_visible {
                    st.anim.begin(target, slide_y);
                } else if st.anim.active {
                    st.anim.target_rect = target;
                }
                st.anim.active
            })
            .unwrap_or(false);
            apply_popup_dwm(self.hover_hwnd, theme);
            if !was_visible {
                apply_reveal_start(
                    self.hover_hwnd,
                    None,
                    target,
                    slide_y,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else if !anim_active {
                unsafe {
                    let _ = SetLayeredWindowAttributes(self.hover_hwnd, COLORREF(0), 255, LWA_ALPHA);
                    let _ = SetWindowPos(
                        self.hover_hwnd,
                        None,
                        target.x,
                        target.y,
                        target.w,
                        target.h,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
            unsafe {
                let _ = InvalidateRect(Some(self.hover_hwnd), None, false);
            }
            self.hover_visible_flag.set(true);
        }

        pub fn hide_hover_preview(&self) {
            if self.destroyed.get() {
                return;
            }
            with_state::<HoverState, _>(self.hover_hwnd, |st| {
                st.anim.cancel();
            });
            stop_reveal_timer(self.hover_hwnd);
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
            let is_palette = matches!(kind, PopupKind::CommandPalette);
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
            let (_, max_scroll, _) =
                build_popover_regions_with_scroll(&kind, &data, w as i32, h as i32, dpi_scale, 0);
            let init_sel = None;
            let bgra = render_popover_bgra_scrolled_sel(
                &kind,
                &data,
                theme,
                dpi_scale,
                w,
                h,
                None,
                init_sel,
                0,
            );

            let was_visible = self.popover_open_flag.get();
            let slide_y = scale_px(7, dpi_scale);

            let palette_edit = with_state::<PopoverState, _>(self.popover_hwnd, |st| {
                let kind_changed = st.kind.as_ref() != Some(&kind);
                st.kind = Some(kind.clone());
                st.data = Some(data);
                st.anchor_rect = screen_rect;
                st.theme_id = theme.id;
                st.dpi_scale = dpi_scale;
                st.width = w;
                st.height = h;
                st.hovered_idx = None;
                st.selected_idx = init_sel;
                st.scroll_offset = 0;
                st.max_scroll = max_scroll;
                st.wheel_accum = 0;
                st.opened_at = if is_auto { None } else { Some(Instant::now()) };
                st.reasserted_focus = false;
                st.bgra = bgra;
                if is_palette {
                    st.palette_edit_style.apply(st.palette_edit_hwnd, theme, dpi_scale);
                    if kind_changed || !was_visible {
                        st.palette_suppress_en_change = true;
                        unsafe {
                            let _ = SetWindowTextW(st.palette_edit_hwnd, &HSTRING::from(""));
                        }
                        st.palette_suppress_en_change = false;
                    }
                }
                if !was_visible {
                    st.anim.begin(target, slide_y);
                } else {
                    st.anim.cancel();
                }
                st.palette_edit_hwnd
            });
            *self.popover_kind.borrow_mut() = Some(kind);
            *self.last_deactivated.borrow_mut() = None;
            self.popover_open_flag.set(true);

            apply_popup_dwm(self.popover_hwnd, theme);
            let flags = if is_auto {
                SWP_NOACTIVATE | SWP_SHOWWINDOW
            } else {
                SWP_SHOWWINDOW
            };
            if !was_visible {
                apply_reveal_start(self.popover_hwnd, Some(HWND_TOP), target, slide_y, flags);
            } else {
                stop_reveal_timer(self.popover_hwnd);
                unsafe {
                    let _ = SetLayeredWindowAttributes(self.popover_hwnd, COLORREF(0), 255, LWA_ALPHA);
                    let _ = SetWindowPos(
                        self.popover_hwnd,
                        Some(HWND_TOP),
                        target.x,
                        target.y,
                        target.w,
                        target.h,
                        flags,
                    );
                }
            }
            if let Some(pe) = palette_edit {
                unsafe {
                    if is_palette {
                        let er = compute_palette_edit_rect(w as i32, dpi_scale);
                        let _ = SetWindowPos(
                            pe,
                            None,
                            er.x,
                            er.y,
                            er.w,
                            er.h,
                            SWP_NOZORDER | SWP_SHOWWINDOW,
                        );
                    } else {
                        let _ = ShowWindow(pe, SW_HIDE);
                    }
                }
            }
            if !is_auto && unsafe { IsWindow(Some(self.popover_hwnd)).as_bool() } {
                unsafe {
                    let _ = SetForegroundWindow(self.popover_hwnd);
                    let _ = SetActiveWindow(self.popover_hwnd);
                    if is_palette {
                        if let Some(pe) = palette_edit {
                            let _ = SetFocus(Some(pe));
                        }
                    }
                }
            }
            unsafe {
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
                let is_palette = matches!(kind, PopupKind::CommandPalette);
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
                let (regions, max_scroll, _) = build_popover_regions_with_scroll(
                    kind,
                    &data,
                    w as i32,
                    h as i32,
                    dpi_scale,
                    st.scroll_offset,
                );
                let scroll_offset = st.scroll_offset.clamp(0, max_scroll);
                if st
                    .selected_idx
                    .is_some_and(|i| regions.get(i).and_then(|r| r.action.as_ref()).is_none())
                {
                    st.selected_idx = None;
                }
                if is_palette {
                    st.palette_edit_style.apply(st.palette_edit_hwnd, theme, dpi_scale);
                    if st.selected_idx.is_none() {
                        st.selected_idx = regions.iter().position(|r| r.action.is_some());
                    }
                }
                let bgra = render_popover_bgra_scrolled_sel(
                    kind,
                    &data,
                    theme,
                    dpi_scale,
                    w,
                    h,
                    st.hovered_idx,
                    st.selected_idx,
                    scroll_offset,
                );
                st.data = Some(data);
                st.theme_id = theme.id;
                st.dpi_scale = dpi_scale;
                st.width = w;
                st.height = h;
                st.scroll_offset = scroll_offset;
                st.max_scroll = max_scroll;
                st.bgra = bgra;
                if resized && st.anim.active {
                    st.anim.target_rect = target;
                }
                Some((resized, target, st.anim.active, is_palette, st.palette_edit_hwnd))
            })
            .flatten();
            if let Some((resized, target, anim_active, is_palette, pe)) = updated {
                apply_popup_dwm(self.popover_hwnd, theme);
                unsafe {
                    if !anim_active {
                        let _ = SetLayeredWindowAttributes(
                            self.popover_hwnd,
                            COLORREF(0),
                            255,
                            LWA_ALPHA,
                        );
                    }
                    if resized && !anim_active {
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
                    if is_palette {
                        let er = compute_palette_edit_rect(target.w, dpi_scale);
                        let _ = SetWindowPos(
                            pe,
                            None,
                            er.x,
                            er.y,
                            er.w,
                            er.h,
                            SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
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
            stop_reveal_timer(self.popover_hwnd);
            with_state::<PopoverState, _>(self.popover_hwnd, |st| {
                st.kind = None;
                st.data = None;
                st.hovered_idx = None;
                st.selected_idx = None;
                st.wheel_accum = 0;
                st.opened_at = None;
                st.reasserted_focus = false;
                st.anim.cancel();
                st.palette_suppress_en_change = true;
                unsafe {
                    let _ = SetWindowTextW(st.palette_edit_hwnd, &HSTRING::from(""));
                    let _ = ShowWindow(st.palette_edit_hwnd, SW_HIDE);
                }
                st.palette_suppress_en_change = false;
            });
            if unsafe { IsWindow(Some(self.popover_hwnd)).as_bool() } {
                unsafe {
                    let _ = ShowWindow(self.popover_hwnd, SW_HIDE);
                }
            }
            *self.popover_kind.borrow_mut() = None;
            self.popover_open_flag.set(false);
        }

        pub fn move_autocomplete_selection(&self, delta: isize) {
            if self.destroyed.get() || !self.popover_open_flag.get() {
                return;
            }
            let dirty = with_state::<PopoverState, _>(self.popover_hwnd, |st| {
                if !matches!(st.kind, Some(PopupKind::Autocomplete)) {
                    return false;
                }
                move_state_selection(st, delta)
            })
            .unwrap_or(false);
            if dirty {
                unsafe {
                    let _ = InvalidateRect(Some(self.popover_hwnd), None, false);
                }
            }
        }

        pub fn take_selected_autocomplete_action(&self) -> Option<PopupAction> {
            if self.destroyed.get() || !self.popover_open_flag.get() {
                return None;
            }
            with_state::<PopoverState, _>(self.popover_hwnd, |st| {
                if !matches!(st.kind, Some(PopupKind::Autocomplete)) {
                    return None;
                }
                let sel = st.selected_idx?;
                let (kind, data) = (st.kind.as_ref()?, st.data.as_ref()?);
                let (regions, _, _) = build_popover_regions_with_scroll(
                    kind,
                    data,
                    st.width as i32,
                    st.height as i32,
                    st.dpi_scale,
                    st.scroll_offset,
                );
                regions.get(sel).and_then(|r| r.action.clone())
            })
            .flatten()
        }

        pub fn update_find_match_count(&self, current: usize, total: usize) {
            if self.destroyed.get() || !self.find_visible_flag.get() {
                return;
            }
            let dirty = with_state::<FindBarState, _>(self.find_hwnd, |st| {
                st.match_current = current;
                st.match_total = total;
                let text = st.match_text();
                st.bgra = render_find_bar_bgra_ex(
                    theme_by_id(st.theme_id),
                    st.dpi_scale,
                    st.width,
                    st.height,
                    st.hovered_btn,
                    st.case_sensitive,
                    &text,
                );
                true
            })
            .unwrap_or(false);
            if dirty {
                unsafe {
                    let _ = InvalidateRect(Some(self.find_hwnd), None, false);
                }
            }
        }

        pub fn find_case_sensitive(&self) -> bool {
            with_state::<FindBarState, _>(self.find_hwnd, |st| st.case_sensitive).unwrap_or(false)
        }

        pub fn find_query_text(&self) -> String {
            with_state::<FindBarState, _>(self.find_hwnd, |st| read_hwnd_text(st.edit_hwnd))
                .unwrap_or_default()
        }

        pub fn toggle_find_case_sensitive(&self) -> (String, bool) {
            let result = with_state::<FindBarState, _>(self.find_hwnd, |st| {
                st.case_sensitive = !st.case_sensitive;
                let q = read_hwnd_text(st.edit_hwnd);
                st.last_query_nonempty = !q.is_empty();
                let text = st.match_text();
                st.bgra = render_find_bar_bgra_ex(
                    theme_by_id(st.theme_id),
                    st.dpi_scale,
                    st.width,
                    st.height,
                    st.hovered_btn,
                    st.case_sensitive,
                    &text,
                );
                (q, st.case_sensitive)
            })
            .unwrap_or_default();
            unsafe {
                let _ = InvalidateRect(Some(self.find_hwnd), None, false);
            }
            result
        }

        pub fn reposition_if_open(
            &self,
            settings_anchor: Rect,
            palette_anchor: Rect,
            find_viewport: Rect,
            theme: &ThemeTokens,
            dpi_scale: f32,
        ) {
            if self.destroyed.get() {
                return;
            }
            if self.popover_open_flag.get() {
                let repo = with_state::<PopoverState, _>(self.popover_hwnd, |st| {
                    let kind = st.kind.as_ref()?;
                    let new_anchor = match kind {
                        PopupKind::SettingsDrawer(_) if !settings_anchor.is_empty() => {
                            settings_anchor
                        }
                        PopupKind::CommandPalette if !palette_anchor.is_empty() => palette_anchor,
                        _ => return None,
                    };
                    let data = st.data.as_ref()?;
                    st.anchor_rect = new_anchor;
                    let (pref_w, pref_h) = popover_preferred_size(kind, data, dpi_scale);
                    let mon = monitor_work_bounds(new_anchor);
                    let target = compute_anchored_popup_rect(new_anchor, pref_w, pref_h, mon);
                    st.anim.cancel();
                    Some((target, matches!(kind, PopupKind::CommandPalette), st.palette_edit_hwnd))
                })
                .flatten();
                if let Some((target, is_palette, pe)) = repo {
                    unsafe {
                        let _ = SetWindowPos(
                            self.popover_hwnd,
                            Some(HWND_TOP),
                            target.x,
                            target.y,
                            target.w,
                            target.h,
                            SWP_NOACTIVATE,
                        );
                        if is_palette {
                            let er = compute_palette_edit_rect(target.w, dpi_scale);
                            let _ = SetWindowPos(
                                pe,
                                None,
                                er.x,
                                er.y,
                                er.w,
                                er.h,
                                SWP_NOZORDER | SWP_NOACTIVATE,
                            );
                        }
                    }
                }
            }
            if self.find_visible_flag.get() && !find_viewport.is_empty() {
                let (bw, bh) = find_bar_size(dpi_scale);
                let mon = monitor_work_bounds(find_viewport);
                let pref_x = find_viewport.right() - bw - scale_px(12, dpi_scale);
                let pref_y = find_viewport.y + scale_px(10, dpi_scale);
                let max_x = (mon.right() - bw).max(mon.x);
                let max_y = (mon.bottom() - bh).max(mon.y);
                let x = pref_x.clamp(mon.x, max_x);
                let y = pref_y.clamp(mon.y, max_y);
                let edit_r = compute_find_bar_edit_rect(bw, bh, dpi_scale);
                let edit_hwnd = with_state::<FindBarState, _>(self.find_hwnd, |st| {
                    st.anim.cancel();
                    st.dpi_scale = dpi_scale;
                    st.width = bw as u32;
                    st.height = bh as u32;
                    let text = st.match_text();
                    st.bgra = render_find_bar_bgra_ex(
                        theme,
                        dpi_scale,
                        bw as u32,
                        bh as u32,
                        st.hovered_btn,
                        st.case_sensitive,
                        &text,
                    );
                    st.edit_hwnd
                });
                unsafe {
                    let _ = SetWindowPos(
                        self.find_hwnd,
                        Some(HWND_TOP),
                        x,
                        y,
                        bw,
                        bh,
                        SWP_NOACTIVATE,
                    );
                    if let Some(eh) = edit_hwnd {
                        let _ = SetWindowPos(
                            eh,
                            None,
                            edit_r.x,
                            edit_r.y,
                            edit_r.w,
                            edit_r.h,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                    let _ = InvalidateRect(Some(self.find_hwnd), None, false);
                }
            }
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
            let edit_r = compute_find_bar_edit_rect(bw, bh, dpi_scale);

            let was_visible = self.find_visible_flag.get();
            let slide_y = scale_px(7, dpi_scale);
            let target = Rect::new(x, y, bw, bh);

            let edit_hwnd = with_state::<FindBarState, _>(self.find_hwnd, |st| {
                st.theme_id = theme.id;
                st.dpi_scale = dpi_scale;
                st.width = bw as u32;
                st.height = bh as u32;
                st.hovered_btn = None;
                let text = st.match_text();
                st.bgra = render_find_bar_bgra_ex(
                    theme,
                    dpi_scale,
                    bw as u32,
                    bh as u32,
                    None,
                    st.case_sensitive,
                    &text,
                );
                st.edit_style.apply(st.edit_hwnd, theme, dpi_scale);
                if !was_visible {
                    st.anim.begin(target, slide_y);
                } else {
                    st.anim.cancel();
                }
                st.edit_hwnd
            });

            apply_popup_dwm(self.find_hwnd, theme);
            if !was_visible {
                apply_reveal_start(
                    self.find_hwnd,
                    Some(HWND_TOP),
                    target,
                    slide_y,
                    SWP_SHOWWINDOW,
                );
            } else {
                stop_reveal_timer(self.find_hwnd);
                unsafe {
                    let _ = SetLayeredWindowAttributes(self.find_hwnd, COLORREF(0), 255, LWA_ALPHA);
                    let _ = SetWindowPos(
                        self.find_hwnd,
                        Some(HWND_TOP),
                        x,
                        y,
                        bw,
                        bh,
                        SWP_SHOWWINDOW,
                    );
                }
            }
            unsafe {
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
                let text = st.match_text();
                st.bgra = render_find_bar_bgra_ex(
                    theme,
                    dpi_scale,
                    st.width,
                    st.height,
                    st.hovered_btn,
                    st.case_sensitive,
                    &text,
                );
                st.edit_style.apply(st.edit_hwnd, theme, dpi_scale);
            });
            apply_popup_dwm(self.find_hwnd, theme);
            unsafe {
                let _ = InvalidateRect(Some(self.find_hwnd), None, false);
            }
        }

        pub fn hide_find_bar(&self) {
            if self.destroyed.get() {
                return;
            }
            stop_reveal_timer(self.find_hwnd);
            with_state::<FindBarState, _>(self.find_hwnd, |st| {
                st.anim.cancel();
                st.match_current = 0;
                st.match_total = 0;
                st.last_query_nonempty = false;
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
            with_state::<PopoverState, _>(self.popover_hwnd, |st| {
                st.palette_edit_style.destroy(st.palette_edit_hwnd);
            });
            with_state::<FindBarState, _>(self.find_hwnd, |st| {
                st.edit_style.destroy(st.edit_hwnd);
            });
            for hwnd in [self.hover_hwnd, self.popover_hwnd, self.find_hwnd] {
                stop_reveal_timer(hwnd);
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

    fn apply_popup_dwm(hwnd: HWND, theme: &ThemeTokens) {
        let dark: i32 = i32::from(theme.is_dark);
        let round: i32 = DWMWCP_ROUND.0;
        let fallback = if theme.is_dark {
            Color::hex(0x000000)
        } else {
            Color::hex(0xFFFFFF)
        };
        let base_bg = theme.bg.opaque_over(fallback);
        let eff_border = theme.border.opaque_over(base_bg);
        let border_color: u32 = color_to_colorref(eff_border).0;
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
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWINDOWATTRIBUTE(DWM_BORDER_COLOR_ATTR as i32),
                &border_color as *const _ as *const _,
                size_of::<u32>() as u32,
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
            WM_TIMER => {
                if wparam.0 == TIMER_ID_POPUP_ANIM {
                    let step = with_state::<HoverState, _>(hwnd, |st| st.anim.step()).flatten();
                    apply_reveal_step(hwnd, step);
                }
                LRESULT(0)
            }
            WM_NCDESTROY => {
                stop_reveal_timer(hwnd);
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

    fn move_state_selection(st: &mut PopoverState, delta: isize) -> bool {
        let (Some(ref kind), Some(ref data)) = (&st.kind, &st.data) else {
            return false;
        };
        let (regions, max_scroll, content_clip) = build_popover_regions_with_scroll(
            kind,
            data,
            st.width as i32,
            st.height as i32,
            st.dpi_scale,
            st.scroll_offset,
        );
        let interactive: Vec<usize> = regions
            .iter()
            .enumerate()
            .filter_map(|(i, r)| r.action.as_ref().map(|_| i))
            .collect();
        if interactive.is_empty() {
            return false;
        }
        let next_pos = match st
            .selected_idx
            .and_then(|sel| interactive.iter().position(|&i| i == sel))
        {
            Some(cur) => {
                let len = interactive.len() as isize;
                (cur as isize + delta).rem_euclid(len) as usize
            }
            None if delta >= 0 => 0,
            None => interactive.len() - 1,
        };
        let next_idx = interactive[next_pos];
        st.selected_idx = Some(next_idx);
        st.max_scroll = max_scroll;
        if let Some(clip) = content_clip {
            if let Some(reg) = regions.get(next_idx) {
                if reg.clip.is_some() {
                    if reg.rect.y < clip.y {
                        st.scroll_offset =
                            (st.scroll_offset - (clip.y - reg.rect.y)).clamp(0, max_scroll);
                    } else if reg.rect.bottom() > clip.bottom() {
                        st.scroll_offset = (st.scroll_offset + (reg.rect.bottom() - clip.bottom()))
                            .clamp(0, max_scroll);
                    }
                }
            }
        }
        let theme = theme_by_id(st.theme_id);
        st.bgra = render_popover_bgra_scrolled_sel(
            kind,
            data,
            theme,
            st.dpi_scale,
            st.width,
            st.height,
            st.hovered_idx,
            st.selected_idx,
            st.scroll_offset,
        );
        true
    }

    fn trigger_selected_popover_state(st: &PopoverState, fallback_first: bool) -> bool {
        let (Some(ref kind), Some(ref data)) = (&st.kind, &st.data) else {
            return false;
        };
        let (regions, _, _) = build_popover_regions_with_scroll(
            kind,
            data,
            st.width as i32,
            st.height as i32,
            st.dpi_scale,
            st.scroll_offset,
        );
        let idx = st.selected_idx.or_else(|| {
            if fallback_first {
                regions.iter().position(|r| r.action.is_some())
            } else {
                None
            }
        });
        if let Some(action) = idx.and_then(|i| regions.get(i)).and_then(|r| r.action.clone()) {
            let _ = st.action_tx.send(action);
            (st.wake_ui)();
            true
        } else {
            false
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
                    let fg = GetForegroundWindow();
                    let next_hwnd = HWND(lparam.0 as *mut _);
                    let (should_hide, reassert_focus) = with_state::<PopoverState, _>(hwnd, |st| {
                        let is_auto = matches!(st.kind, Some(PopupKind::Autocomplete));
                        if !is_auto && st.open_flag.get() {
                            let within_grace = !st.reasserted_focus
                                && st
                                    .opened_at
                                    .is_some_and(|t| t.elapsed() < Duration::from_millis(160));
                            let owner = st.owner_hwnd;
                            let owned_handoff = next_hwnd == owner
                                || fg == owner
                                || (!fg.0.is_null() && IsChild(owner, fg).as_bool())
                                || (!next_hwnd.0.is_null() && IsChild(owner, next_hwnd).as_bool());
                            if within_grace && owned_handoff {
                                st.reasserted_focus = true;
                                return (false, true);
                            }
                            if let Some(prev_kind) = st.kind.take() {
                                *st.last_deactivated.borrow_mut() =
                                    Some((prev_kind, Instant::now()));
                            }
                            st.data = None;
                            st.hovered_idx = None;
                            st.selected_idx = None;
                            st.wheel_accum = 0;
                            st.opened_at = None;
                            st.reasserted_focus = false;
                            st.anim.cancel();
                            st.open_flag.set(false);
                            st.palette_suppress_en_change = true;
                            let _ = SetWindowTextW(st.palette_edit_hwnd, &HSTRING::from(""));
                            let _ = ShowWindow(st.palette_edit_hwnd, SW_HIDE);
                            st.palette_suppress_en_change = false;
                            (true, false)
                        } else {
                            (false, false)
                        }
                    })
                    .unwrap_or((false, false));
                    if reassert_focus {
                        let ok = IsWindow(Some(hwnd)).as_bool()
                            && SetForegroundWindow(hwnd).as_bool();
                        if !ok {
                            let _ = with_state::<PopoverState, _>(hwnd, |st| {
                                if let Some(prev_kind) = st.kind.take() {
                                    *st.last_deactivated.borrow_mut() =
                                        Some((prev_kind, Instant::now()));
                                }
                                st.data = None;
                                st.hovered_idx = None;
                                st.opened_at = None;
                                st.reasserted_focus = false;
                                st.anim.cancel();
                                st.open_flag.set(false);
                            });
                            stop_reveal_timer(hwnd);
                            let _ = ShowWindow(hwnd, SW_HIDE);
                        }
                    } else if should_hide {
                        stop_reveal_timer(hwnd);
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                }
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_CTLCOLOREDIT => {
                let hdc = HDC(wparam.0 as *mut _);
                if let Some(brush_raw) = with_state::<PopoverState, _>(hwnd, |st| {
                    if lparam.0 == st.palette_edit_hwnd.0 as isize {
                        SetBkColor(hdc, COLORREF(st.palette_edit_style.bg_color.get()));
                        SetTextColor(hdc, COLORREF(st.palette_edit_style.fg_color.get()));
                        st.palette_edit_style.brush.get()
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
                if ctrl_id == PALETTE_EDIT_CTRL_ID && notify == EN_CHANGE {
                    let _ = with_state::<PopoverState, _>(hwnd, |st| {
                        if !st.palette_suppress_en_change
                            && matches!(st.kind, Some(PopupKind::CommandPalette))
                        {
                            let query = read_hwnd_text(st.palette_edit_hwnd);
                            let _ = st.action_tx.send(PopupAction::CommandPaletteQuery(query));
                            (st.wake_ui)();
                        }
                    });
                }
                LRESULT(0)
            }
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
                    let next = hit_test_region_index_scrolled(
                        kind,
                        data,
                        st.width as i32,
                        st.height as i32,
                        st.dpi_scale,
                        st.scroll_offset,
                        x,
                        y,
                    );
                    if next != st.hovered_idx {
                        st.hovered_idx = next;
                        let theme = theme_by_id(st.theme_id);
                        st.bgra = render_popover_bgra_scrolled_sel(
                            kind,
                            data,
                            theme,
                            st.dpi_scale,
                            st.width,
                            st.height,
                            next,
                            st.selected_idx,
                            st.scroll_offset,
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
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let dirty = with_state::<PopoverState, _>(hwnd, |st| {
                    if st.max_scroll <= 0 {
                        return false;
                    }
                    let (Some(ref kind), Some(ref data)) = (&st.kind, &st.data) else {
                        return false;
                    };
                    let step = scale_px(40, st.dpi_scale).max(16) as i64;
                    st.wheel_accum = st.wheel_accum.saturating_add(delta);
                    let scroll_delta = -((st.wheel_accum as i64 * step) / 120) as i32;
                    if scroll_delta == 0 {
                        return false;
                    }
                    let consumed = ((scroll_delta as i64 * 120) / step) as i32;
                    st.wheel_accum = st.wheel_accum.saturating_add(consumed);
                    let next_scroll = (st.scroll_offset.saturating_add(scroll_delta))
                        .clamp(0, st.max_scroll);
                    if next_scroll == st.scroll_offset {
                        st.wheel_accum = 0;
                        return false;
                    }
                    st.scroll_offset = next_scroll;
                    st.hovered_idx = None;
                    let theme = theme_by_id(st.theme_id);
                    st.bgra = render_popover_bgra_scrolled_sel(
                        kind,
                        data,
                        theme,
                        st.dpi_scale,
                        st.width,
                        st.height,
                        None,
                        st.selected_idx,
                        next_scroll,
                    );
                    true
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
                            st.bgra = render_popover_bgra_scrolled_sel(
                                kind,
                                data,
                                theme,
                                st.dpi_scale,
                                st.width,
                                st.height,
                                None,
                                st.selected_idx,
                                st.scroll_offset,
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
                    if let Some(action) = hit_test_popover_scrolled(
                        kind,
                        data,
                        st.width as i32,
                        st.height as i32,
                        st.dpi_scale,
                        st.scroll_offset,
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
                let vk = wparam.0 as u16;
                if vk == 0x1B {
                    let should_hide = with_state::<PopoverState, _>(hwnd, |st| {
                        let was_open = st.open_flag.get();
                        st.kind = None;
                        st.data = None;
                        st.hovered_idx = None;
                        st.selected_idx = None;
                        st.wheel_accum = 0;
                        st.opened_at = None;
                        st.reasserted_focus = false;
                        st.anim.cancel();
                        st.open_flag.set(false);
                        st.palette_suppress_en_change = true;
                        let _ = SetWindowTextW(st.palette_edit_hwnd, &HSTRING::from(""));
                        let _ = ShowWindow(st.palette_edit_hwnd, SW_HIDE);
                        st.palette_suppress_en_change = false;
                        let _ = st.action_tx.send(PopupAction::Dismiss);
                        (st.wake_ui)();
                        was_open
                    })
                    .unwrap_or(false);
                    if should_hide {
                        stop_reveal_timer(hwnd);
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                    return LRESULT(0);
                }
                if vk == 0x28 || vk == 0x26 || vk == 0x09 {
                    let delta = if vk == 0x26
                        || (vk == 0x09 && GetKeyState(VK_SHIFT.0 as i32) < 0)
                    {
                        -1
                    } else {
                        1
                    };
                    let dirty = with_state::<PopoverState, _>(hwnd, |st| {
                        move_state_selection(st, delta)
                    })
                    .unwrap_or(false);
                    if dirty {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    return LRESULT(0);
                }
                if vk == 0x0D || vk == 0x20 {
                    let triggered = with_state::<PopoverState, _>(hwnd, |st| {
                        trigger_selected_popover_state(st, false)
                    })
                    .unwrap_or(false);
                    if triggered {
                        return LRESULT(0);
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_TIMER => {
                if wparam.0 == TIMER_ID_POPUP_ANIM {
                    let step = with_state::<PopoverState, _>(hwnd, |st| st.anim.step()).flatten();
                    apply_reveal_step(hwnd, step);
                }
                LRESULT(0)
            }
            WM_NCDESTROY => {
                stop_reveal_timer(hwnd);
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<PopoverState>;
                if !ptr.is_null() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    let boxed = Box::from_raw(ptr);
                    if let Ok(st) = boxed.try_borrow() {
                        st.palette_edit_style.destroy(st.palette_edit_hwnd);
                    }
                    drop(boxed);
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
                    let dirty = with_state::<FindBarState, _>(hwnd, |st| {
                        if !st.suppress_en_change {
                            let query = read_hwnd_text(st.edit_hwnd);
                            st.last_query_nonempty = !query.is_empty();
                            if query.is_empty() {
                                st.match_current = 0;
                                st.match_total = 0;
                            }
                            let text = st.match_text();
                            st.bgra = render_find_bar_bgra_ex(
                                theme_by_id(st.theme_id),
                                st.dpi_scale,
                                st.width,
                                st.height,
                                st.hovered_btn,
                                st.case_sensitive,
                                &text,
                            );
                            let _ = st.action_tx.send(PopupAction::FindQuery {
                                query,
                                forward: true,
                            });
                            (st.wake_ui)();
                            return true;
                        }
                        false
                    })
                    .unwrap_or(false);
                    if dirty {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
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
                    let (_, _, case_r, prev_r, next_r, close_r) =
                        compute_find_bar_controls(st.width as i32, st.height as i32, st.dpi_scale);
                    let next = if prev_r.contains(x, y) {
                        Some(0)
                    } else if next_r.contains(x, y) {
                        Some(1)
                    } else if close_r.contains(x, y) {
                        Some(2)
                    } else if case_r.contains(x, y) {
                        Some(3)
                    } else {
                        None
                    };
                    if next != st.hovered_btn {
                        st.hovered_btn = next;
                        let text = st.match_text();
                        st.bgra = render_find_bar_bgra_ex(
                            theme_by_id(st.theme_id),
                            st.dpi_scale,
                            st.width,
                            st.height,
                            next,
                            st.case_sensitive,
                            &text,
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
                        let text = st.match_text();
                        st.bgra = render_find_bar_bgra_ex(
                            theme_by_id(st.theme_id),
                            st.dpi_scale,
                            st.width,
                            st.height,
                            None,
                            st.case_sensitive,
                            &text,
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
                    let (_, _, case_r, prev_r, next_r, close_r) =
                        compute_find_bar_controls(st.width as i32, st.height as i32, st.dpi_scale);
                    if case_r.contains(x, y) {
                        let _ = st.action_tx.send(PopupAction::FindToggleCase);
                        (st.wake_ui)();
                        let _ = SetFocus(Some(st.edit_hwnd));
                    } else if prev_r.contains(x, y) {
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
            WM_TIMER => {
                if wparam.0 == TIMER_ID_POPUP_ANIM {
                    let step = with_state::<FindBarState, _>(hwnd, |st| st.anim.step()).flatten();
                    apply_reveal_step(hwnd, step);
                }
                LRESULT(0)
            }
            WM_NCDESTROY => {
                stop_reveal_timer(hwnd);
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

    unsafe extern "system" fn palette_edit_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        uid_subclass: usize,
        dw_ref_data: usize,
    ) -> LRESULT {
        let pop_hwnd = HWND(dw_ref_data as *mut _);
        match msg {
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                let alt = GetKeyState(VK_MENU.0 as i32) < 0;
                let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                if vk == 0x26 || vk == 0x28 || vk == 0x09 {
                    let delta = if vk == 0x26 || (vk == 0x09 && shift) {
                        -1
                    } else {
                        1
                    };
                    let dirty = with_state::<PopoverState, _>(pop_hwnd, |st| {
                        move_state_selection(st, delta)
                    })
                    .unwrap_or(false);
                    if dirty {
                        let _ = InvalidateRect(Some(pop_hwnd), None, false);
                    }
                    return LRESULT(0);
                }
                if vk == 0x0D {
                    let _ = with_state::<PopoverState, _>(pop_hwnd, |st| {
                        trigger_selected_popover_state(st, true);
                    });
                    return LRESULT(0);
                }
                if vk == 0x1B {
                    let _ = with_state::<PopoverState, _>(pop_hwnd, |st| {
                        let _ = st.action_tx.send(PopupAction::Dismiss);
                        (st.wake_ui)();
                    });
                    return LRESULT(0);
                }
                if vk == 0x41 && ctrl && !alt && !shift {
                    let _ = SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                    return LRESULT(0);
                }
                if vk == 0x08 && ctrl && !alt && !shift {
                    delete_prev_word_in_edit(hwnd);
                    return LRESULT(0);
                }
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            WM_CHAR => {
                let ch = wparam.0 as u32;
                if ch == 0x0D || ch == 0x0A || ch == 0x1B || ch == 0x01 || ch == 0x7F {
                    return LRESULT(0);
                }
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(hwnd, Some(palette_edit_subclass_proc), uid_subclass);
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            _ => DefSubclassProc(hwnd, msg, wparam, lparam),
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
                let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                let alt = GetKeyState(VK_MENU.0 as i32) < 0;
                let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                if vk == 0x0D {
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
                if vk == 0x41 && ctrl && !alt && !shift {
                    let _ = SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                    return LRESULT(0);
                }
                if vk == 0x08 && ctrl && !alt && !shift {
                    delete_prev_word_in_edit(hwnd);
                    return LRESULT(0);
                }
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            WM_CHAR => {
                let ch = wparam.0 as u32;
                if ch == 0x0D || ch == 0x0A || ch == 0x1B || ch == 0x01 || ch == 0x7F {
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
            target_muted: false,
            target_tab_can_sleep: true,
            target_tab_is_visible: false,
            target_tab_can_split: true,
            target_has_right_tabs: true,
            target_has_other_tabs: true,
            can_reopen_closed: true,
            target_is_focused: true,
            command_palette_items: vec![
                CommandEntry {
                    icon: IconId::Plus,
                    title: "Yeni Sekme".to_string(),
                    subtitle: "Yeni sekme aç".to_string(),
                    badge: Some("Ctrl+T".to_string()),
                    action: PopupAction::Navigate(crate::config::HOME_PAGE_URL.to_string()),
                },
                CommandEntry {
                    icon: IconId::Settings,
                    title: "Ayarlar".to_string(),
                    subtitle: "anvil://settings".to_string(),
                    badge: Some("Ctrl+,".to_string()),
                    action: PopupAction::Navigate(crate::config::SETTINGS_PAGE_URL.to_string()),
                },
            ],
            command_palette_query: String::new(),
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
            matching_passwords: vec![PasswordSummary {
                id: 101,
                site_name: "Example".to_string(),
                host: "example.com".to_string(),
                username: "ali@example.com".to_string(),
            }],
            saved_passwords: vec![PasswordSummary {
                id: 101,
                site_name: "Example".to_string(),
                host: "example.com".to_string(),
                username: "ali@example.com".to_string(),
            }],
            saved_password_count: 1,
            confirm_clear_passwords: false,
            password_import_status: None,
            privacy_status: None,
        }
    }

    fn collect_actions_for(kind: &PopupKind, data: &PopoverData, dpi: f32) -> Vec<PopupAction> {
        let (w, h) = popover_preferred_size(kind, data, dpi);
        let (_, max_scroll, _) = build_popover_regions_with_scroll(kind, data, w, h, dpi, 0);
        let mut found = Vec::new();
        let mut offsets = vec![0];
        if max_scroll > 0 {
            offsets.push(max_scroll / 2);
            offsets.push(max_scroll);
        }
        for scroll in offsets {
            for y in (0..h).step_by(4) {
                for x in (0..w).step_by(6) {
                    if let Some(action) = hit_test_popover_scrolled(kind, data, w, h, dpi, scroll, x, y) {
                        if !found.contains(&action) {
                            found.push(action);
                        }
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
    fn popover_hit_testing_covers_all_six_settings_categories_passwords_and_menus() {
        let data = sample_popover_data();

        // General category
        let gen_actions = collect_actions_for(&PopupKind::SettingsDrawer(SettingsCategory::General), &data, 1.0);
        for cat in SettingsCategory::ALL {
            assert!(gen_actions.contains(&PopupAction::SetSettingsCategory(cat)));
        }
        assert!(gen_actions.contains(&PopupAction::SetStartupBehavior(StartupBehavior::OpenHomepage)));
        assert!(gen_actions.contains(&PopupAction::SetHomepage("https://www.google.com/".to_string())));
        assert!(gen_actions.contains(&PopupAction::SetHomepageToCurrent));
        assert!(gen_actions.contains(&PopupAction::SetNewTabBehavior(NewTabBehavior::Blank)));
        assert!(gen_actions.contains(&PopupAction::SetSearchEngine(SearchEngine::Brave)));
        assert!(gen_actions.contains(&PopupAction::SetDefaultZoomPercent(125)));

        // Appearance category (all 10 themes + toggles + tab bar position)
        let app_actions = collect_actions_for(&PopupKind::SettingsDrawer(SettingsCategory::Appearance), &data, 1.0);
        for theme in all_themes() {
            assert!(
                app_actions.contains(&PopupAction::SelectTheme(theme.id)),
                "missing SelectTheme tile for {:?}",
                theme.id
            );
        }
        assert!(app_actions.contains(&PopupAction::SetTabBarPosition(TabBarPosition::Top)));
        assert!(app_actions.contains(&PopupAction::SetSidebarExpanded(true)));
        assert!(app_actions.contains(&PopupAction::ToggleShowHomeButton));
        assert!(app_actions.contains(&PopupAction::ToggleShowRamPill));
        assert!(app_actions.contains(&PopupAction::ToggleShowWorkspaces));
        assert!(app_actions.contains(&PopupAction::ToggleHoverPreview));

        // Passwords category
        let pw_actions = collect_actions_for(&PopupKind::SettingsDrawer(SettingsCategory::Passwords), &data, 1.0);
        assert!(pw_actions.contains(&PopupAction::ImportPasswordsCsv));
        assert!(pw_actions.contains(&PopupAction::TogglePasswordAutosave));
        assert!(pw_actions.contains(&PopupAction::ToggleGeneralAutofill));
        assert!(pw_actions.contains(&PopupAction::DeleteSavedPassword(101)));
        assert!(pw_actions.contains(&PopupAction::ClearAllPasswords));

        // Armed two-step confirmation swaps label to confirmation prompt.
        let (unarmed_regions, _, _) = build_popover_regions_with_scroll(
            &PopupKind::SettingsDrawer(SettingsCategory::Passwords),
            &data,
            640,
            560,
            1.0,
            0,
        );
        assert!(unarmed_regions.iter().any(|r| matches!(
            &r.kind,
            RegionKind::PillButton { label, primary: false, .. } if label == "Tüm Şifreleri Sil"
        )));
        let mut armed_data = data.clone();
        armed_data.confirm_clear_passwords = true;
        let (armed_regions, _, _) = build_popover_regions_with_scroll(
            &PopupKind::SettingsDrawer(SettingsCategory::Passwords),
            &armed_data,
            640,
            560,
            1.0,
            0,
        );
        assert!(armed_regions.iter().any(|r| matches!(
            &r.kind,
            RegionKind::PillButton { label, primary: true, active: true, .. } if label == "Emin misiniz? Tekrar Tıkla"
        )));

        // Performance category
        let perf_actions = collect_actions_for(&PopupKind::SettingsDrawer(SettingsCategory::Performance), &data, 1.0);
        assert!(perf_actions.contains(&PopupAction::SetAutoSleepMinutes(2)));
        assert!(perf_actions.contains(&PopupAction::SetAutoSleepMinutes(0)));
        assert!(perf_actions.contains(&PopupAction::SetWorkspaceGraceSeconds(5)));
        assert!(perf_actions.contains(&PopupAction::SleepBackgroundTabsNow));
        assert!(perf_actions.contains(&PopupAction::AddNeverSleepDomain("example.com".to_string())));

        // Privacy category
        let priv_cat_actions = collect_actions_for(&PopupKind::SettingsDrawer(SettingsCategory::Privacy), &data, 1.0);
        assert!(priv_cat_actions.contains(&PopupAction::ToggleAdblockGlobal));
        assert!(priv_cat_actions.contains(&PopupAction::RefreshAdblockLists));
        assert!(priv_cat_actions.contains(&PopupAction::ToggleClearHistoryOnExit));
        assert!(priv_cat_actions.contains(&PopupAction::ClearHistoryNow));
        assert!(priv_cat_actions.contains(&PopupAction::ClearPreviewCacheNow));

        // Updates category
        let upd_actions = collect_actions_for(&PopupKind::SettingsDrawer(SettingsCategory::Updates), &data, 1.0);
        assert!(upd_actions.contains(&PopupAction::PickDownloadDir));
        assert!(upd_actions.contains(&PopupAction::ToggleAutoCheckUpdates));
        assert!(upd_actions.contains(&PopupAction::CheckForUpdates));

        // Passwords popover (with match & empty)
        let pop_pw = collect_actions_for(&PopupKind::PasswordsPopover, &data, 1.0);
        assert!(pop_pw.contains(&PopupAction::AutofillPassword(101)));
        assert!(pop_pw.contains(&PopupAction::CopyPassword(101)));
        let mut empty_pw_data = data.clone();
        empty_pw_data.matching_passwords.clear();
        let pop_pw_empty = collect_actions_for(&PopupKind::PasswordsPopover, &empty_pw_data, 1.0);
        assert!(pop_pw_empty.contains(&PopupAction::ImportPasswordsCsv));

        let shield_actions = collect_actions_for(&PopupKind::ShieldMenu, &data, 1.0);
        assert!(shield_actions.contains(&PopupAction::ToggleAdblockSite("example.com".to_string())));
        assert!(shield_actions.contains(&PopupAction::ToggleAdblockGlobal));

        let ram_actions = collect_actions_for(&PopupKind::RamMenu, &data, 1.0);
        assert!(ram_actions.contains(&PopupAction::SleepAllInactive));

        let ctx_actions = collect_actions_for(&PopupKind::TabContextMenu(7), &data, 1.0);
        assert!(ctx_actions.contains(&PopupAction::ToggleMuteTab(7)));
        assert!(ctx_actions.contains(&PopupAction::ReloadTab(7)));
        assert!(ctx_actions.contains(&PopupAction::CopyTabUrl(7)));
        assert!(ctx_actions.contains(&PopupAction::BookmarkTab(7)));
        assert!(ctx_actions.contains(&PopupAction::TogglePinTab(7)));
        assert!(ctx_actions.contains(&PopupAction::SleepTabNow(7)));
        assert!(ctx_actions.contains(&PopupAction::OpenTabInSplit(7)));
        assert!(ctx_actions.contains(&PopupAction::MoveTabWorkspace(7, 2)));
        assert!(ctx_actions.contains(&PopupAction::MoveTabWorkspace(7, 3)));
        assert!(ctx_actions.contains(&PopupAction::DuplicateTab(7)));
        assert!(ctx_actions.contains(&PopupAction::CloseTabsToRight(7)));
        assert!(ctx_actions.contains(&PopupAction::CloseOtherTabs(7)));
        assert!(ctx_actions.contains(&PopupAction::ReopenClosedTab));
        assert!(ctx_actions.contains(&PopupAction::CloseTab(7)));

        let mut unfocused_ctx = data.clone();
        unfocused_ctx.target_is_focused = false;
        let (unfoc_regs, _, _) = build_popover_regions_with_scroll(
            &PopupKind::TabContextMenu(7),
            &unfocused_ctx,
            252,
            520,
            1.0,
            0,
        );
        assert!(unfoc_regs.iter().any(|r| matches!(
            &r.kind,
            RegionKind::MenuRow { label, shortcut, .. } if label == "Kapat" && shortcut.is_empty()
        )));

        let palette_actions = collect_actions_for(&PopupKind::CommandPalette, &data, 1.0);
        assert!(palette_actions.contains(&PopupAction::Navigate(crate::config::SETTINGS_PAGE_URL.to_string())));

        let (pw, ph) = popover_preferred_size(&PopupKind::CommandPalette, &data, 1.0);
        let pbuf = render_popover_bgra_scrolled_sel(
            &PopupKind::CommandPalette,
            &data,
            theme_by_id(ThemeId::LiquidGlass),
            1.0,
            pw as u32,
            ph as u32,
            None,
            Some(3),
            0,
        );
        assert_eq!(pbuf.len(), (pw * ph * 4) as usize);
        assert!(pbuf.as_chunks::<4>().0.iter().all(|px| px[3] == 255));

        let (fw, fh) = find_bar_size(1.0);
        let fbuf = render_find_bar_bgra_ex(
            theme_by_id(ThemeId::LiquidGlass),
            1.0,
            fw as u32,
            fh as u32,
            Some(3),
            true,
            "2/14",
        );
        assert_eq!(fbuf.len(), (fw * fh * 4) as usize);
        assert!(fbuf.as_chunks::<4>().0.iter().all(|px| px[3] == 255));

        let mut priv_data = data.clone();
        priv_data.is_private = true;
        let priv_menu = collect_actions_for(&PopupKind::MainMenu, &priv_data, 1.0);
        assert!(!priv_menu.contains(&PopupAction::ToggleBookmark));
        assert!(priv_menu.contains(&PopupAction::OpenSettings));

        let priv_perf = collect_actions_for(&PopupKind::SettingsDrawer(SettingsCategory::Performance), &priv_data, 1.0);
        assert!(
            !priv_perf.iter().any(|a| matches!(a, PopupAction::AddNeverSleepDomain(_))),
            "private mode SettingsDrawer must not emit AddNeverSleepDomain"
        );
        assert!(
            !priv_perf.iter().any(|a| matches!(a, PopupAction::RemoveNeverSleepDomain(_))),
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

        let frosted = theme_by_id(ThemeId::LiquidGlass);
        let (sw, sh) = popover_preferred_size(&PopupKind::SettingsDrawer(SettingsCategory::Appearance), &data, 1.0);
        let buf = render_popover_bgra(
            &PopupKind::SettingsDrawer(SettingsCategory::Appearance),
            &data,
            frosted,
            1.0,
            sw as u32,
            sh as u32,
            None,
        );
        assert_eq!(buf.len(), (sw * sh * 4) as usize);
        assert!(buf.as_chunks::<4>().0.iter().all(|px| px[3] == 255));

        // Top-tab hover preview drops below anchor, and tooltip renders cleanly.
        let top_tab = Rect::new(120, 4, 180, 30);
        let mon = Rect::new(0, 0, 1280, 720);
        let below = compute_hover_preview_rect_at(top_tab, mon, 1.0, true);
        assert!(below.y >= top_tab.bottom());
        assert!(below.right() <= mon.right());
        let (tw, th) = tooltip_preferred_size("Çalışma Alanı: Genel (3 sekme)", 1.0);
        let tip_buf = render_tooltip_bgra("Çalışma Alanı: Genel (3 sekme)", frosted, 1.0, tw as u32, th as u32);
        assert_eq!(tip_buf.len(), (tw * th * 4) as usize);
        assert!(tip_buf.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
    }

    #[test]
    fn settings_drawer_hit_tests_check_and_install_update_actions() {
        let mut data = sample_popover_data();
        let kind = PopupKind::SettingsDrawer(SettingsCategory::Updates);
        let idle_actions = collect_actions_for(&kind, &data, 1.0);
        assert!(idle_actions.contains(&PopupAction::CheckForUpdates));
        assert!(!idle_actions.contains(&PopupAction::InstallUpdate));

        data.update_busy = true;
        let busy_actions = collect_actions_for(&kind, &data, 1.0);
        assert!(!busy_actions.contains(&PopupAction::CheckForUpdates));
        assert!(!busy_actions.contains(&PopupAction::InstallUpdate));

        data.update_busy = false;
        data.update_available_version = Some("0.2.0".to_string());
        data.update_status_text = "Yeni sürüm hazır: v0.2.0".to_string();
        let avail_actions = collect_actions_for(&kind, &data, 1.0);
        assert!(avail_actions.contains(&PopupAction::InstallUpdate));
        assert!(!avail_actions.contains(&PopupAction::CheckForUpdates));

        // Verify zero overlap across all 6 categories at scroll=0 and max_scroll.
        data.saved_passwords = (1..=14)
            .map(|i| PasswordSummary {
                id: i,
                site_name: format!("Site {i}"),
                host: format!("s{i}.example"),
                username: format!("user{i}@s{i}.example"),
            })
            .collect();
        data.saved_password_count = 14;
        for cat in SettingsCategory::ALL {
            let ck = PopupKind::SettingsDrawer(cat);
            let (w, h) = popover_preferred_size(&ck, &data, 1.0);
            assert_eq!((w, h), (SETTINGS_W_LOGICAL, SETTINGS_H_LOGICAL));
            let (regions, max_scroll, _) = build_popover_regions_with_scroll(&ck, &data, w, h, 1.0, 0);
            if cat == SettingsCategory::Passwords {
                assert!(max_scroll > 0, "Passwords with 14 rows should be scrollable");
            }
            for (i, a) in regions.iter().enumerate() {
                if a.clip.is_none() {
                    assert!(
                        a.rect.x >= 0 && a.rect.y >= 0 && a.rect.right() <= w && a.rect.bottom() <= h,
                        "{cat:?} fixed region {i} {:?} overflows {w}x{h}",
                        a.rect
                    );
                }
                for (j, b) in regions.iter().enumerate().skip(i + 1) {
                    if a.clip != b.clip {
                        continue;
                    }
                    let overlap_x = a.rect.x.max(b.rect.x) < a.rect.right().min(b.rect.right());
                    let overlap_y = a.rect.y.max(b.rect.y) < a.rect.bottom().min(b.rect.bottom());
                    assert!(
                        !(overlap_x && overlap_y),
                        "{cat:?} regions {i} {:?} and {j} {:?} overlap",
                        a.rect,
                        b.rect
                    );
                }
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
