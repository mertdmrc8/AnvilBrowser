mod layout;
mod layout_settings;
mod render;
#[cfg(windows)]
mod host;
#[cfg(windows)]
mod host_procs;

pub use self::layout::{
    compute_anchored_popup_rect, compute_find_bar_buttons, compute_find_bar_controls,
    compute_find_bar_edit_rect, compute_hover_preview_rect, compute_hover_preview_rect_at,
    compute_palette_edit_rect, compute_status_pill_rect, compute_tooltip_rect,
    compute_tooltip_rect_dpi, find_bar_size, popover_preferred_size, status_pill_preferred_size,
    tooltip_preferred_size,
};
pub(crate) use self::layout::hit_test_popover_scrolled;
pub use self::render::{
    render_find_bar_bgra, render_find_bar_bgra_ex, render_hover_preview_card,
    render_popover_bgra, render_popover_bgra_scrolled, render_popover_bgra_scrolled_sel,
    render_status_pill_bgra, render_tooltip_bgra,
};
use self::render::PopupRenderer;
#[cfg(windows)]
pub use self::host::PopupHost;
#[cfg(not(windows))]
pub struct PopupHost;

use std::cell::RefCell;
use std::path::PathBuf;


use crate::config::{NewTabBehavior, SearchEngine, Settings, StartupBehavior, TabBarPosition};
use crate::session::{TabId, WorkspaceId};
use crate::storage::{Bookmark, DownloadEntry, HistoryEntry};
use crate::theme::ThemeId;
use crate::ui::icons::IconId;
use crate::ui::layout::Rect;
use crate::ui::renderer::TextAlign;

pub const HOVER_CARD_WIDTH_LOGICAL: i32 = 248;
pub const HOVER_CARD_HEIGHT_LOGICAL: i32 = 174;
pub(super) const HOVER_CARD_GAP_LOGICAL: i32 = 8;
pub(super) const ANCHOR_GAP_LOGICAL: i32 = 4;
pub(super) const MAX_PREVIEW_FILE_BYTES: u64 = 4 * 1024 * 1024;
pub(super) const MAX_LIBRARY_ITEMS: usize = 8;
pub(super) const MAX_AUTOCOMPLETE_ITEMS: usize = 6;
pub(super) const MAX_NEVER_SLEEP_CHIPS: usize = 16;
pub(super) const MAX_SAVED_PASSWORD_ROWS: usize = 50;
pub(super) const MAX_MATCHING_PASSWORD_ROWS: usize = 8;
pub(super) const SETTINGS_W_LOGICAL: i32 = 640;
pub(super) const SETTINGS_H_LOGICAL: i32 = 560;
pub(super) const SETTINGS_RAIL_W_LOGICAL: i32 = 152;
pub(super) const SETTINGS_HDR_H_LOGICAL: i32 = 44;
pub(super) const DWM_BORDER_COLOR_ATTR: u32 = 34;

thread_local! {
    pub(super) static POPUP_RENDERER: RefCell<PopupRenderer> = RefCell::new(PopupRenderer::new());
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
    TakeScreenshot,
    ToggleBookmark,
    RemoveBookmark(String),
    OpenDownload(i64),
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
pub(super) struct HitRegion {
    pub(super) rect: Rect,
    pub(super) action: Option<PopupAction>,
    pub(super) kind: RegionKind,
    pub(super) clip: Option<Rect>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum RegionKind {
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


#[cfg(test)]
mod tests;
