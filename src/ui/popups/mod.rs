mod layout;
mod layout_settings;
mod render;
#[cfg(windows)]
mod host;
#[cfg(windows)]
mod host_procs;

pub use self::layout::{
    compute_anchored_popup_rect, compute_bookmark_edit_rect, compute_find_bar_buttons,
    compute_find_bar_controls, compute_find_bar_edit_rect, compute_hover_preview_rect,
    compute_hover_preview_rect_at, compute_palette_edit_rect, compute_screenshot_preview_anchor,
    compute_status_pill_rect, compute_tooltip_rect, compute_tooltip_rect_dpi,
    compute_workspace_rename_edit_rect, find_bar_size, popover_preferred_size,
    status_pill_preferred_size, tooltip_preferred_size,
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


use crate::config::{
    AnimationSpeed, NewTabBehavior, SearchEngine, Settings, StartupBehavior, TabBarPosition,
};
use crate::session::{TabGroupColor, TabId, WorkspaceId};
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
pub(super) const MAX_LIBRARY_ITEMS: usize = 50;
pub(super) const MAX_AUTOCOMPLETE_ITEMS: usize = 8;
pub(super) const MAX_NEVER_SLEEP_CHIPS: usize = 16;
pub(super) const MAX_SAVED_PASSWORD_ROWS: usize = 50;
pub(super) const MAX_MATCHING_PASSWORD_ROWS: usize = 8;
pub(super) const MAX_DOWNLOAD_FLYOUT_ITEMS: usize = 6;
pub(super) const MAX_BOOKMARK_GROUPS_VISIBLE: usize = 6;
pub(super) const MAX_RAM_MENU_TABS: usize = 12;
pub(super) const MAX_FOLDER_POPOVER_VISIBLE: usize = 8;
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
pub struct BookmarkPopoverModel {
    pub url: String,
    pub title: String,
    pub domain: String,
    pub current_group: String,
    pub groups: Vec<String>,
    pub just_added: bool,
    pub creating_folder: bool,
    pub new_folder_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RamTabEntry {
    pub id: TabId,
    pub title: String,
    pub domain: String,
    pub is_sleeping: bool,
    pub is_protected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadFlyoutItem {
    pub db_id: Option<i64>,
    pub download_id: Option<u64>,
    pub filename: String,
    pub status: String,
    pub progress_percent: Option<u8>,
    pub bytes_received: u64,
    pub total_bytes: Option<u64>,
    pub dest_path: String,
    pub file_exists: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadsPopoverModel {
    pub items: Vec<DownloadFlyoutItem>,
    pub active_count: usize,
    pub is_private: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionPopoverModel {
    pub request_id: u64,
    pub origin: String,
    pub permission: String,
    pub permission_label: String,
    pub is_private: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenshotPreviewModel {
    pub path: String,
    pub filename: String,
    pub preview_w: u32,
    pub preview_h: u32,
    /// Premultiplied RGBA8 pixels (empty if decode failed -> fallback camera icon box).
    pub preview_rgba: std::sync::Arc<[u8]>,
}

pub fn permission_label_tr(perm: &str) -> &'static str {
    match perm.trim().to_ascii_lowercase().as_str() {
        "camera" => "Kamera",
        "microphone" => "Mikrofon",
        "geolocation" => "Konum",
        "notifications" => "Bildirimler",
        "clipboard_read" | "clipboard" => "Pano Okuma",
        "autoplay" | "media_autoplay" => "Otomatik Oynatma",
        "local_fonts" => "Yerel Yazı Tipleri",
        "window_management" => "Pencere Yönetimi",
        "file_read_write" => "Dosya Erişimi",
        "midi" => "MIDI Cihazları",
        "multiple_automatic_downloads" => "Çoklu İndirme",
        "other_sensors" => "Sensörler",
        _ => "Site İzni",
    }
}

pub fn format_bytes_tr(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavePasswordModel {
    pub host: String,
    pub username: String,
    /// Masked display only (e.g. `"••••••••"`). Never holds plaintext password.
    pub password_mask: String,
    pub is_update: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlBarContextModel {
    pub has_selection: bool,
    pub has_text: bool,
    pub can_paste: bool,
    pub can_copy_clean: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabSwitcherEntry {
    pub tab_id: TabId,
    pub title: String,
    pub domain: String,
    pub is_sleeping: bool,
    pub playing_audio: bool,
    pub muted: bool,
    pub preview_path: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabSearchOpenEntry {
    pub tab_id: TabId,
    pub workspace_id: WorkspaceId,
    pub workspace_name: String,
    pub title: String,
    pub domain: String,
    pub url: String,
    pub is_active: bool,
    pub is_sleeping: bool,
    pub playing_audio: bool,
    pub muted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabSearchClosedEntry {
    pub closed_index: usize,
    pub title: String,
    pub domain: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaHubEntry {
    pub tab_id: TabId,
    pub workspace_id: WorkspaceId,
    pub workspace_name: String,
    pub title: String,
    pub domain: String,
    pub playing_audio: bool,
    pub muted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PopupKind {
    ShieldMenu,
    SiteInfoPopover,
    ZoomPopover,
    RamMenu,
    MainMenu,
    SettingsDrawer(SettingsCategory),
    PasswordsPopover,
    SavePasswordPopover(SavePasswordModel),
    UrlBarContextMenu(UrlBarContextModel),
    BookmarkPopover(BookmarkPopoverModel),
    BookmarkFolderPopover {
        title: String,
        items: Vec<Bookmark>,
    },
    BookmarkContextMenu(Bookmark),
    DownloadsPopover(DownloadsPopoverModel),
    MediaHubPopover,
    PermissionPopover(PermissionPopoverModel),
    ScreenshotPreview(ScreenshotPreviewModel),
    LibraryDrawer(LibraryTab),
    Autocomplete,
    TabContextMenu(TabId),
    TabGroupContextMenu {
        group_id: u64,
        renaming: bool,
        name_draft: String,
    },
    NavHistoryMenu {
        forward: bool,
        entries: Vec<(usize, String)>,
    },
    WorkspaceContextMenu {
        workspace_id: WorkspaceId,
        renaming: bool,
        name_draft: String,
    },
    CommandPalette,
    TabSwitcher {
        items: Vec<TabSwitcherEntry>,
        selected: usize,
    },
    TabSearch {
        query: String,
    },
    FindBar,
}

impl PopupKind {
    /// Returns `true` when two popovers occupy the same logical slot (ignoring dynamic model payloads
    /// such as live download progress ticks or updated bookmark groups).
    pub fn same_slot(&self, other: &PopupKind) -> bool {
        match (self, other) {
            (PopupKind::DownloadsPopover(_), PopupKind::DownloadsPopover(_)) => true,
            (PopupKind::MediaHubPopover, PopupKind::MediaHubPopover) => true,
            (PopupKind::BookmarkPopover(a), PopupKind::BookmarkPopover(b)) => a.url == b.url,
            (
                PopupKind::BookmarkFolderPopover { title: a, .. },
                PopupKind::BookmarkFolderPopover { title: b, .. },
            ) => a == b,
            (PopupKind::BookmarkContextMenu(a), PopupKind::BookmarkContextMenu(b)) => {
                a.url == b.url
            }
            (PopupKind::PermissionPopover(a), PopupKind::PermissionPopover(b)) => {
                a.request_id == b.request_id
            }
            (PopupKind::ScreenshotPreview(_), PopupKind::ScreenshotPreview(_)) => true,
            (PopupKind::SavePasswordPopover(_), PopupKind::SavePasswordPopover(_)) => true,
            (PopupKind::UrlBarContextMenu(_), PopupKind::UrlBarContextMenu(_)) => true,
            (
                PopupKind::NavHistoryMenu { forward: a, .. },
                PopupKind::NavHistoryMenu { forward: b, .. },
            ) => a == b,
            (
                PopupKind::WorkspaceContextMenu { workspace_id: a, .. },
                PopupKind::WorkspaceContextMenu { workspace_id: b, .. },
            ) => a == b,
            (
                PopupKind::TabGroupContextMenu { group_id: a, .. },
                PopupKind::TabGroupContextMenu { group_id: b, .. },
            ) => a == b,
            (PopupKind::TabSwitcher { .. }, PopupKind::TabSwitcher { .. }) => true,
            (PopupKind::TabSearch { .. }, PopupKind::TabSearch { .. }) => true,
            _ => self == other,
        }
    }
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
    ClearSiteCookies(String),
    ToggleForceDarkDomain(String),
    SetSitePermission {
        origin: String,
        permission: String,
        state: Option<bool>,
    },
    ZoomStep(i16),
    ZoomReset,
    CheckForUpdates,
    InstallUpdate,
    OpenReleasePage,
    RestartBrowser,
    SleepAllInactive,
    TogglePinTab(TabId),
    ToggleMuteTab(TabId),
    ReloadTab(TabId),
    CopyTabUrl(TabId),
    CopyCleanTabUrl(TabId),
    BookmarkTab(TabId),
    SleepTabNow(TabId),
    OpenTabInSplit(TabId),
    MoveTabToNewWindow(TabId),
    MergeTabToOtherWindow(TabId),
    MoveTabWorkspace(TabId, WorkspaceId),
    SwitchWorkspace(WorkspaceId),
    SleepWorkspaceInactiveTabs(WorkspaceId),
    CreateWorkspaceQuick,
    BeginRenameWorkspace(WorkspaceId),
    WorkspaceRenameInput(String),
    RenameWorkspace(WorkspaceId, String),
    DeleteWorkspaceFromMenu(WorkspaceId),
    JumpTabHistory(usize),
    ToggleSplitView,
    ToggleSidebar,
    ToggleGameFlowMode,
    ClearBrowsingData,
    DuplicateTab(TabId),
    CloseTabsToRight(TabId),
    CloseOtherTabs(TabId),
    ReopenClosedTab,
    CloseTab(TabId),
    Navigate(String),
    SwitchToTab(TabId),
    OpenLibrary(LibraryTab),
    OpenCommandPalette,
    OpenTabSearch,
    TabSearchQuery(String),
    CloseTabFromSearch(TabId),
    ReopenClosedTabAt(usize),
    TabSwitcherSelect(usize),
    ToggleReaderMode,
    FocusMediaTab(WorkspaceId, TabId),
    ToggleMediaPlayback(TabId),
    RequestMediaPip(TabId),
    FillUrlEdit(String),
    AddTabToNewGroup(TabId),
    SetTabGroup(TabId, Option<u64>),
    BeginRenameTabGroup(u64),
    TabGroupRenameInput(String),
    RenameTabGroup(u64, String),
    CycleTabGroupColor(u64),
    SetTabGroupColor(u64, TabGroupColor),
    SleepTabGroup(u64),
    UngroupTabGroup(u64),
    CloseTabGroup(u64),
    CloseDuplicateTabs,
    OpenShortcuts,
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
    SetAnimationSpeed(AnimationSpeed),
    ToggleHoverPreview,
    ToggleShowHomeButton,
    ToggleShowBookmarksBar,
    ToggleShowRamPill,
    ToggleShowWorkspaces,
    SetWorkspaceGraceSeconds(u32),
    SleepBackgroundTabsNow,
    TogglePasswordAutosave,
    ToggleGeneralAutofill,
    ImportChromeAll,
    ImportPasswordsCsv,
    DeleteSavedPassword(i64),
    ClearAllPasswords,
    AutofillPassword(i64),
    CopyPassword(i64),
    ConfirmSaveCapturedPassword,
    NeverSavePasswordForDomain(String),
    UrlBarCut,
    UrlBarCopy,
    UrlBarCopyClean,
    UrlBarPaste,
    UrlBarPasteAndGo,
    UrlBarSelectAll,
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
    OpenScreenshot(String),
    RevealScreenshot(String),
    CopyScreenshotImage(String),
    ToggleBookmark,
    SetBookmarkGroup {
        url: String,
        group_name: String,
    },
    BookmarkEditInput(String),
    BookmarkToggleNewFolder(bool),
    BookmarkCreateFolder(String),
    UpdateBookmarkMeta {
        url: String,
        title: String,
        group_name: String,
    },
    OpenBookmarkInNewTab(String),
    OpenBookmarkInSplit(String),
    OpenBookmarksInNewTabs(Vec<String>),
    CopyText(String),
    EditBookmark(Bookmark),
    RemoveBookmarkByUrl(String),
    OpenHomeFromBookmark,
    RemoveBookmark(String),
    OpenDownload(i64),
    DownloadPause {
        download_id: Option<u64>,
        db_id: Option<i64>,
    },
    DownloadResume {
        download_id: Option<u64>,
        db_id: Option<i64>,
    },
    DownloadCancel {
        download_id: Option<u64>,
        db_id: Option<i64>,
    },
    DownloadOpen {
        db_id: Option<i64>,
        dest_path: String,
    },
    DownloadReveal {
        db_id: Option<i64>,
        dest_path: String,
    },
    OpenAllDownloads,
    ResolvePermission {
        request_id: u64,
        allow: bool,
        remember: bool,
    },
    PermissionDismissed(u64),
    PopupHidden,
    FindQuery {
        query: String,
        forward: bool,
        is_incremental: bool,
    },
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
    pub custom_action: Option<PopupAction>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PopoverData {
    pub is_private: bool,
    pub current_url: String,
    pub current_origin: String,
    pub current_domain: String,
    pub current_tls_valid: Option<bool>,
    pub current_is_insecure_http: bool,
    pub current_zoom_percent: u16,
    pub current_tab_blocked: u32,
    pub total_blocked: u32,
    pub adblock_enabled: bool,
    pub adblock_paused_on_site: bool,
    pub adblock_refresh_status: Option<String>,
    pub adblock_refreshing: bool,
    pub update_status_text: String,
    pub update_available_version: Option<String>,
    pub update_missing_sha256: bool,
    pub update_busy: bool,
    pub update_restart_ready: bool,
    pub is_bookmarked: bool,
    pub ram_mb: u64,
    pub ram_breakdown: crate::memory::RamBreakdown,
    pub ram_tabs: Vec<RamTabEntry>,
    pub active_tab_count: usize,
    pub live_bg_tab_count: usize,
    pub sleeping_tab_count: usize,
    pub settings: Settings,
    pub focused_tab_id: TabId,
    pub focused_tab_pinned: bool,
    pub target_tab_id: Option<TabId>,
    pub target_tab_pinned: bool,
    pub target_tab_bookmarked: bool,
    pub target_tab_bookmarkable: bool,
    pub target_muted: bool,
    pub target_tab_can_sleep: bool,
    pub target_tab_is_visible: bool,
    pub target_tab_can_split: bool,
    pub can_detach_to_window: bool,
    pub can_merge_to_other_window: bool,
    pub target_has_right_tabs: bool,
    pub target_has_other_tabs: bool,
    pub can_reopen_closed: bool,
    pub target_is_focused: bool,
    pub command_palette_items: Vec<CommandEntry>,
    pub command_palette_query: String,
    pub tab_search_open: Vec<TabSearchOpenEntry>,
    pub tab_search_closed: Vec<TabSearchClosedEntry>,
    pub media_hub_items: Vec<MediaHubEntry>,
    pub target_tab_group_id: Option<u64>,
    pub active_workspace_groups: Vec<(u64, String, TabGroupColor)>,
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
    PrimaryPill {
        label: String,
    },
    ImagePreview,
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
    CardBg,
    TabSwitcherCard {
        title: String,
        domain: String,
        is_sleeping: bool,
        playing_audio: bool,
        muted: bool,
        preview_path: Option<PathBuf>,
        is_selected: bool,
    },
    TabGroupColorSwatch {
        color: TabGroupColor,
        selected: bool,
    },
    DownloadProgressBar {
        percent: Option<u8>,
        paused: bool,
    },
    Divider,
}


#[cfg(test)]
mod tests;
