use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    HWND, LPARAM, WPARAM,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL};
use windows::Win32::UI::WindowsAndMessaging::{
    IsIconic, PostMessageW, WM_CLOSE,
};

use crate::adblock_engine::AdblockService;
use crate::config::{
    canonical_internal_url, TabBarPosition, DOWNLOADS_PAGE_URL, HISTORY_PAGE_URL,
    HOME_PAGE_URL, PASSWORDS_PAGE_URL, SETTINGS_PAGE_URL,
};
use crate::passwords::{self};
use crate::session::{
    TabId, TabLifecycleState, WorkspaceId, DEFAULT_NEW_TAB_URL,
};
use crate::platform::webview::PermissionDecision;
use crate::storage::{fold_tr_unicode, AutocompleteKind, DEFAULT_BOOKMARK_GROUP};
use crate::theme::{theme_by_id, ThemeId};
use crate::ui::anim::ChromeMotionState;
use crate::ui::icons::IconId;
use crate::ui::layout::{
    scale_px,
    HitTarget, Rect,
};
use crate::ui::popups::{
    permission_label_tr, AutocompleteEntry, BookmarkPopoverModel, CommandEntry,
    DownloadFlyoutItem, DownloadsPopoverModel, HoverPreviewData, LibraryTab, MediaHubEntry,
    PasswordSummary, PermissionPopoverModel, PopoverData, PopupAction, PopupKind, RamTabEntry,
    SavePasswordModel, SettingsCategory, TabSearchClosedEntry, TabSearchOpenEntry,
    TabSwitcherEntry, UrlBarContextModel,
};
use crate::ui::BookmarkBarSlot;
use crate::updater::{self, UpdateEvent};
use crate::url_input::{extract_domain, resolve_omnibox_with_custom};

use super::actions::toggle_adblock_paused_domain;


use super::app_core::*;
use super::win32_helpers::*;
use super::wnd_proc::with_ctx;

pub(super) fn prune_permissions_for_tabs(
    active: &mut Option<PendingPermissionUi>,
    queue: &mut std::collections::VecDeque<PendingPermissionUi>,
    tab_ids: &[TabId],
) -> Option<PendingPermissionUi> {
    if tab_ids.is_empty() {
        return None;
    }
    queue.retain(|p| !tab_ids.contains(&p.tab_id));
    if active
        .as_ref()
        .is_some_and(|p| tab_ids.contains(&p.tab_id))
    {
        active.take()
    } else {
        None
    }
}

pub(super) fn pop_next_live_permission(
    queue: &mut std::collections::VecDeque<PendingPermissionUi>,
    mut is_live: impl FnMut(TabId) -> bool,
) -> (Option<PendingPermissionUi>, Vec<u64>) {
    let mut skipped = Vec::new();
    while let Some(next) = queue.pop_front() {
        if is_live(next.tab_id) {
            return (Some(next), skipped);
        }
        skipped.push(next.request_id);
    }
    (None, skipped)
}

pub(super) fn push_private_completed_download(
    records: &mut std::collections::VecDeque<PrivateDownloadRecord>,
    record: PrivateDownloadRecord,
) {
    records.retain(|r| r.download_id != record.download_id);
    records.push_front(record);
    records.truncate(MAX_PRIVATE_DOWNLOAD_RECORDS);
}

pub(super) fn is_insecure_non_loopback_http(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url.trim()) else {
        return false;
    };
    if !parsed.scheme().eq_ignore_ascii_case("http") {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return true;
    };
    !passwords::is_loopback_host(host)
}

pub(super) fn extract_http_origin(url: &str) -> String {
    let Ok(parsed) = url::Url::parse(url.trim()) else {
        return String::new();
    };
    if parsed.scheme().eq_ignore_ascii_case("http")
        || parsed.scheme().eq_ignore_ascii_case("https")
    {
        let origin = parsed.origin().ascii_serialization();
        if origin != "null" {
            return origin;
        }
    }
    String::new()
}

pub(super) fn build_palette_parity_entries(
    workspaces: &[(WorkspaceId, String, usize)],
    active_theme: ThemeId,
    query: &str,
) -> Vec<CommandEntry> {
    let q = fold_tr_unicode(query.trim());
    let matches_q = |title: &str, subtitle: &str| {
        q.is_empty()
            || fold_tr_unicode(title).contains(&q)
            || fold_tr_unicode(subtitle).contains(&q)
    };
    let mut entries = Vec::new();
    let extra_cmds: [(IconId, &str, &str, Option<&str>, PopupAction); 4] = [
        (
            IconId::Split,
            "Bölünmüş Görünüm",
            "İki sekmeyi yan yana görüntüle",
            Some("Ctrl+Shift+S"),
            PopupAction::ToggleSplitView,
        ),
        (
            IconId::Sidebar,
            "Kenar Çubuğunu Aç/Kapat",
            "Sol sekme çubuğunu genişlet veya daralt",
            Some("Alt+S"),
            PopupAction::ToggleSidebar,
        ),
        (
            IconId::Bolt,
            "Oyun / Akış Modu",
            "Düşük RAM ve dikkat dağıtmayan odak modu",
            Some("Ctrl+Alt+G"),
            PopupAction::ToggleGameFlowMode,
        ),
        (
            IconId::Shield,
            "Tarama Verilerini Temizle",
            "Geçmiş, çerezler ve gizlilik ayarları",
            Some("Ctrl+Shift+Del"),
            PopupAction::ClearBrowsingData,
        ),
    ];
    for (icon, title, sub, badge, action) in extra_cmds {
        if matches_q(title, sub) {
            entries.push(CommandEntry {
                icon,
                title: title.to_string(),
                subtitle: sub.to_string(),
                badge: badge.map(str::to_string),
                action,
            });
        }
    }
    for (idx, (ws_id, ws_name, tab_count)) in workspaces.iter().enumerate() {
        let title = format!("Çalışma Alanı: {ws_name}");
        let sub = format!("{tab_count} sekme");
        if matches_q(&title, &sub) {
            let badge = if idx < 9 {
                Some(format!("Ctrl+Alt+{}", idx + 1))
            } else {
                Some("Alan".to_string())
            };
            entries.push(CommandEntry {
                icon: IconId::WsGeneral,
                title,
                subtitle: sub,
                badge,
                action: PopupAction::SwitchWorkspace(*ws_id),
            });
        }
    }
    for theme in crate::theme::all_themes() {
        let title = format!("Tema: {}", theme.name);
        let sub = format!("{} · {}", theme.family.label(), theme.code);
        if matches_q(&title, &sub) {
            let badge = if theme.id == active_theme {
                Some("Aktif".to_string())
            } else {
                Some("Tema".to_string())
            };
            entries.push(CommandEntry {
                icon: IconId::Settings,
                title,
                subtitle: sub,
                badge,
                action: PopupAction::SelectTheme(theme.id),
            });
        }
    }
    entries
}

pub(super) fn resolve_preserved_password_meta(
    existing: Option<&passwords::SavedPasswordRecord>,
    fallback_host: &str,
) -> (String, String) {
    match existing {
        Some(row) => {
            let site_name = if row.site_name.trim().is_empty() {
                fallback_host.to_string()
            } else {
                row.site_name.clone()
            };
            (site_name, row.note.clone())
        }
        None => (fallback_host.to_string(), String::new()),
    }
}

/// Resolves the opt-in omnibox search suggestion endpoint for the configured search engine.
/// Returns `None` when a custom search URL is active or when the chosen engine has no
/// privacy-compatible suggest endpoint (e.g. Brave), so queries are never leaked to Google.
pub(super) fn resolve_search_suggestion_endpoint(
    engine: crate::config::SearchEngine,
    custom_search_url: Option<&str>,
    query: &str,
) -> Option<String> {
    if custom_search_url.is_some() {
        return None;
    }
    let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
    match engine {
        crate::config::SearchEngine::Google => Some(format!(
            "https://suggestqueries.google.com/complete/search?client=firefox&q={encoded}"
        )),
        crate::config::SearchEngine::DuckDuckGo => {
            Some(format!("https://duckduckgo.com/ac/?q={encoded}&type=list"))
        }
        crate::config::SearchEngine::Bing => {
            Some(format!("https://api.bing.com/osjson.aspx?query={encoded}"))
        }
        crate::config::SearchEngine::Brave => None,
    }
}

pub(super) fn finalize_downloads_popover_model(
    mut items: Vec<DownloadFlyoutItem>,
    is_private: bool,
) -> DownloadsPopoverModel {
    let active_count = items
        .iter()
        .filter(|i| i.status == "in_progress" || i.status == "paused")
        .count();
    items.truncate(6);
    DownloadsPopoverModel {
        items,
        active_count,
        is_private,
    }
}

impl BrowserApp {
    pub(super) fn build_popover_data(
        &self,
        target_tab: Option<TabId>,
        autocomplete: Vec<AutocompleteEntry>,
        include_library: bool,
        include_passwords: bool,
    ) -> PopoverData {
        let focused_id = self.session.focused_tab_id();
        let focused_tab = self.session.tab(focused_id);
        let current_url = focused_tab.map(|t| t.url.clone()).unwrap_or_default();
        let current_origin = extract_http_origin(&current_url);
        let current_domain = extract_domain(&current_url).unwrap_or_default();
        let current_tls_valid = focused_tab.and_then(|t| t.tls_valid);
        let current_is_insecure_http = is_insecure_non_loopback_http(&current_url);
        let current_zoom_percent = focused_tab
            .map(|t| (t.zoom_factor * 100.0).round().clamp(25.0, 500.0) as u16)
            .unwrap_or(self.settings.default_zoom_percent);
        let current_tab_blocked = focused_tab.map(|t| t.blocked_count).unwrap_or(0);
        let adblock_paused_on_site =
            AdblockService::is_page_paused(&current_url, &self.settings.adblock_paused_domains);

        let visible_ids = self.session.visible_tab_ids();
        let mut total_blocked = 0u32;
        let mut active_tab_count = 0usize;
        let mut live_bg_tab_count = 0usize;
        let mut sleeping_tab_count = 0usize;
        let mut bg_live_entries: Vec<RamTabEntry> = Vec::new();
        let mut sleeping_entries: Vec<RamTabEntry> = Vec::new();
        for ws in self.session.workspaces() {
            for tab in &ws.tabs {
                total_blocked = total_blocked.saturating_add(tab.blocked_count);
                match tab.lifecycle {
                    TabLifecycleState::Active => active_tab_count += 1,
                    TabLifecycleState::BackgroundLive => {
                        live_bg_tab_count += 1;
                        if !visible_ids.contains(&tab.id) {
                            let domain = extract_domain(&tab.url).unwrap_or_default();
                            let is_protected = tab.pinned
                                || tab.playing_audio
                                || tab.active_download
                                || (!domain.is_empty()
                                    && crate::lifecycle::SleepCoordinator::domain_matches_allowlist(
                                        &domain,
                                        &self.settings.never_sleep_domains,
                                    ));
                            bg_live_entries.push(RamTabEntry {
                                id: tab.id,
                                title: tab.title.clone(),
                                domain,
                                is_sleeping: false,
                                is_protected,
                            });
                        }
                    }
                    TabLifecycleState::Sleeping => {
                        sleeping_tab_count += 1;
                        let domain = extract_domain(&tab.url).unwrap_or_default();
                        sleeping_entries.push(RamTabEntry {
                            id: tab.id,
                            title: tab.title.clone(),
                            domain,
                            is_sleeping: true,
                            is_protected: false,
                        });
                    }
                }
            }
        }
        let mut ram_tabs = bg_live_entries;
        ram_tabs.extend(sleeping_entries);
        ram_tabs.truncate(12);

        let is_bookmarked = !self.is_private
            && autocomplete.is_empty()
            && self.cached_focused_bookmarked;

        let active_tabs = &self.session.active_workspace().tabs;
        let (
            target_pinned,
            target_bookmarked,
            target_bookmarkable,
            target_muted,
            target_can_sleep,
            target_is_visible,
            target_can_split,
            target_has_right_tabs,
            target_has_other_tabs,
            target_is_focused,
        ) = match target_tab.and_then(|tid| self.session.tab(tid)) {
            Some(tab) => {
                let is_vis = visible_ids.contains(&tab.id);
                let can_sleep = tab.lifecycle == TabLifecycleState::BackgroundLive
                    && !tab.active_download
                    && !is_vis;
                let tab_pos = active_tabs.iter().position(|t| t.id == tab.id);
                let in_active_ws = tab_pos.is_some();
                let can_split = in_active_ws
                    && (self.session.active_workspace().split.is_some()
                        || tab.id != self.session.active_workspace().active_tab);
                let has_right = tab_pos
                    .is_some_and(|i| active_tabs[i + 1..].iter().any(|t| !t.pinned));
                let has_other =
                    in_active_ws && active_tabs.iter().any(|t| t.id != tab.id && !t.pinned);
                let is_focused = tab.id == focused_id;
                let bookmarkable = Self::is_bookmarkable_url(&tab.url);
                let bookmarked = !self.is_private
                    && bookmarkable
                    && self
                        .db
                        .as_ref()
                        .and_then(|db| db.is_bookmarked(&tab.url).ok())
                        .unwrap_or(false);
                (
                    tab.pinned,
                    bookmarked,
                    bookmarkable,
                    tab.muted,
                    can_sleep,
                    is_vis,
                    can_split,
                    has_right,
                    has_other,
                    is_focused,
                )
            }
            None => (false, false, false, false, false, false, false, false, false, false),
        };
        let can_detach_to_window = self.session.meaningful_open_tab_count() > 1
            && target_tab
                .and_then(|tid| self.session.tab(tid))
                .is_some_and(|t| !t.active_download);
        let can_merge_to_other_window = target_tab
            .and_then(|tid| self.session.tab(tid))
            .is_some_and(|t| !t.active_download)
            && find_any_other_anvil_window(self.hwnd, self.is_private).is_some();
        let can_reopen_closed = self.session.can_reopen_closed_tab();
        let command_palette_items = if matches!(self.last_popover_kind, Some(PopupKind::CommandPalette)) {
            self.build_command_palette_items(&self.command_palette_query)
        } else {
            Vec::new()
        };
        let (tab_search_open, tab_search_closed) =
            if matches!(self.last_popover_kind, Some(PopupKind::TabSearch { .. })) {
                self.build_tab_search_entries(&self.tab_search_query)
            } else {
                (Vec::new(), Vec::new())
            };
        let media_hub_items = self.build_media_hub_entries();
        let target_tab_group_id = target_tab
            .and_then(|tid| self.session.tab(tid))
            .and_then(|t| t.group_id);
        let active_workspace_groups: Vec<(u64, String, crate::session::TabGroupColor)> = self
            .session
            .active_workspace_groups()
            .iter()
            .map(|g| (g.id, g.name.clone(), g.color))
            .collect();

        let workspaces = self
            .session
            .workspaces()
            .iter()
            .map(|w| (w.id, w.name.clone(), w.badge.clone()))
            .collect();

        let (bookmarks, history, downloads) = if !include_library || self.is_private {
            (Vec::new(), Vec::new(), Vec::new())
        } else if let Some(ref db) = self.db {
            (
                db.list_bookmarks().unwrap_or_default(),
                db.search_history("", 50).unwrap_or_default(),
                db.list_downloads(50).unwrap_or_default(),
            )
        } else {
            (Vec::new(), Vec::new(), Vec::new())
        };

        let (matching_passwords, saved_passwords, saved_password_count) =
            if !include_passwords || self.is_private {
                (Vec::new(), Vec::new(), 0)
            } else if let Some(ref db) = self.db {
            let matching = db
                .find_passwords_for_url(&current_url)
                .unwrap_or_default()
                .into_iter()
                .map(|p| PasswordSummary {
                    id: p.id,
                    site_name: p.site_name,
                    host: p.host,
                    username: p.username,
                })
                .collect();
            let saved = db
                .list_passwords(50)
                .unwrap_or_default()
                .into_iter()
                .map(|p| PasswordSummary {
                    id: p.id,
                    site_name: p.site_name,
                    host: p.host,
                    username: p.username,
                })
                .collect();
            let count = db.count_passwords().unwrap_or(0);
            (matching, saved, count)
        } else {
            (Vec::new(), Vec::new(), 0)
        };

        let (update_status_text, update_available_version, update_busy) =
            self.update_ui_fields();
        let update_missing_sha256 = matches!(
            &self.update_state,
            UpdateUiState::Available(info)
                if info
                    .expected_sha256
                    .as_deref()
                    .map(str::trim)
                    .is_none_or(str::is_empty)
        );
        let update_restart_ready =
            matches!(self.update_state, UpdateUiState::InstalledPortable { .. });
        PopoverData {
            is_private: self.is_private,
            current_url,
            current_origin,
            current_domain,
            current_tls_valid,
            current_is_insecure_http,
            current_zoom_percent,
            current_tab_blocked,
            total_blocked,
            adblock_enabled: self.settings.adblock_enabled,
            adblock_paused_on_site,
            adblock_refresh_status: self.adblock_refresh_status.clone(),
            adblock_refreshing: self.adblock_refreshing,
            update_status_text,
            update_available_version,
            update_missing_sha256,
            update_busy,
            update_restart_ready,
            is_bookmarked,
            ram_mb: self.ram_mb,
            ram_breakdown: self.ram_breakdown,
            ram_tabs,
            active_tab_count,
            live_bg_tab_count,
            sleeping_tab_count,
            settings: self.settings.clone(),
            focused_tab_id: focused_id,
            focused_tab_pinned: focused_tab.is_some_and(|t| t.pinned),
            target_tab_id: target_tab,
            target_tab_pinned: target_pinned,
            target_tab_bookmarked: target_bookmarked,
            target_tab_bookmarkable: target_bookmarkable,
            target_muted,
            target_tab_can_sleep: target_can_sleep,
            target_tab_is_visible: target_is_visible,
            target_tab_can_split: target_can_split,
            can_detach_to_window,
            can_merge_to_other_window,
            target_has_right_tabs,
            target_has_other_tabs,
            can_reopen_closed,
            target_is_focused,
            command_palette_items,
            command_palette_query: self.command_palette_query.clone(),
            tab_search_open,
            tab_search_closed,
            media_hub_items,
            target_tab_group_id,
            active_workspace_groups,
            active_workspace_id: self.session.active_workspace_id(),
            workspaces,
            bookmarks,
            history,
            downloads,
            autocomplete_items: autocomplete,
            matching_passwords,
            saved_passwords,
            saved_password_count,
            confirm_clear_passwords: self.is_clear_passwords_armed(),
            password_import_status: self.password_import_status.clone(),
            privacy_status: self.privacy_status.clone(),
        }
    }

    pub(super) fn build_hover_preview_data(&self, tab_id: TabId) -> Option<HoverPreviewData> {
        let tab = self.session.tab(tab_id)?;
        let domain = extract_domain(&tab.url).unwrap_or_default();
        let is_sleeping = tab.lifecycle == TabLifecycleState::Sleeping;
        let is_protected = tab.pinned
            || (!domain.is_empty()
                && crate::lifecycle::SleepCoordinator::domain_matches_allowlist(
                    &domain,
                    &self.settings.never_sleep_domains,
                ));
        let status_label = if is_sleeping {
            "Uykuda · 0 MB".to_string()
        } else if tab.playing_audio {
            "Ses Açık".to_string()
        } else if is_protected {
            "Korumalı".to_string()
        } else {
            "Aktif".to_string()
        };
        let preview_path = if self.is_private {
            None
        } else {
            tab.preview_path
                .as_ref()
                .map(PathBuf::from)
                .filter(|p| p.is_file())
        };
        Some(HoverPreviewData {
            tab_id,
            title: tab.title.clone(),
            domain,
            status_label,
            is_sleeping,
            preview_path,
        })
    }

    pub(super) fn show_pending_hover_preview(&mut self) {
        if self.is_minimized || self.is_fullscreen() || self.popup_open_flag.get() {
            self.pending_hover = None;
            self.deferred_ops
                .push(DeferredWinOp::CancelHoverTimerAndHide);
            return;
        }
        let Some(item) = self.pending_hover.as_ref() else {
            self.deferred_ops
                .push(DeferredWinOp::CancelHoverTimerAndHide);
            return;
        };
        match item {
            PendingHover::TabPreview(tab_id, client_rect) => {
                let tab_id = *tab_id;
                let client_rect = *client_rect;
                let Some(data) = self.build_hover_preview_data(tab_id) else {
                    self.deferred_ops
                        .push(DeferredWinOp::CancelHoverTimerAndHide);
                    return;
                };
                let screen_rect = client_rect_to_screen(self.hwnd, client_rect);
                self.deferred_ops.push(DeferredWinOp::ShowHoverPreview {
                    screen_rect,
                    data,
                    theme_id: self.settings.theme,
                    dpi_scale: self.dpi_scale,
                    below_anchor: self.layout.is_top_tabs,
                });
            }
            PendingHover::Tooltip(client_rect, text) => {
                let screen_rect = client_rect_to_screen(self.hwnd, *client_rect);
                self.deferred_ops.push(DeferredWinOp::ShowTooltip {
                    screen_rect,
                    text: text.clone(),
                    theme_id: self.settings.theme,
                    dpi_scale: self.dpi_scale,
                });
            }
        }
    }

    pub(super) fn build_command_palette_items(&self, query: &str) -> Vec<CommandEntry> {
        let q = fold_tr_unicode(query.trim());
        let mut items: Vec<CommandEntry> = Vec::new();
        let matches_q = |title: &str, subtitle: &str| {
            q.is_empty()
                || fold_tr_unicode(title).contains(&q)
                || fold_tr_unicode(subtitle).contains(&q)
        };

        // Open tabs first so Ctrl+Shift+P also works as an instant tab switcher, capped so built-in
        // commands and bookmarks are never pushed off the 24-item cap.
        let tab_cap = if q.is_empty() { 8 } else { 10 };
        let mut added_tabs = 0usize;
        'tabs: for ws in self.session.workspaces() {
            for tab in &ws.tabs {
                if added_tabs >= tab_cap {
                    break 'tabs;
                }
                let subtitle = if tab.url.is_empty() {
                    ws.name.clone()
                } else {
                    format!("{} · {}", ws.name, tab.url)
                };
                if matches_q(&tab.title, &subtitle) {
                    items.push(CommandEntry {
                        icon: if tab.playing_audio {
                            IconId::Audio
                        } else {
                            IconId::Globe
                        },
                        title: if tab.title.trim().is_empty() {
                            tab.url.clone()
                        } else {
                            tab.title.clone()
                        },
                        subtitle,
                        badge: Some("Sekme".to_string()),
                        action: PopupAction::SwitchToTab(tab.id),
                    });
                    added_tabs += 1;
                }
            }
        }

        let focused = self.session.focused_tab_id();
        let focused_pinned = self.session.tab(focused).is_some_and(|t| t.pinned);
        let pin_title = if focused_pinned {
            "Sekme Sabitlemesini Kaldır"
        } else {
            "Sekmeyi Sabitle"
        };
        let builtins: Vec<(IconId, &str, &str, Option<&str>, PopupAction)> = vec![
            (IconId::Plus, "Yeni Sekme Aç", "anvil://home", Some("Ctrl+T"), PopupAction::Navigate(self.settings.resolved_new_tab_url())),
            (IconId::Split, "Sekmelerde Ara", "Tüm çalışma alanlarındaki açık ve kapatılan sekmeler", Some("Ctrl+Shift+A"), PopupAction::OpenTabSearch),
            (IconId::Reader, "Okuyucu Modu", "Makaleyi tema uyumlu dikkat dağıtmayan görünümde oku", Some("Alt+R"), PopupAction::ToggleReaderMode),
            (IconId::Close, "Yinelenen Sekmeleri Kapat", "Aynı URL'ye sahip fazla sekmeleri temizle", None, PopupAction::CloseDuplicateTabs),
            (IconId::Settings, "Ayarlar (Tam Sayfa)", "anvil://settings", Some("Ctrl+,"), PopupAction::Navigate(SETTINGS_PAGE_URL.to_string())),
            (IconId::Key, "Şifre Kasası", "anvil://passwords", None, PopupAction::Navigate(PASSWORDS_PAGE_URL.to_string())),
            (IconId::Download, "Chrome'dan Hepsini Aktar (Ayarlar, Yer İmleri, Şifreler)", "Tek tıkla Chrome profili içe aktarma", None, PopupAction::ImportChromeAll),
            (IconId::Reload, "Geçmiş", "anvil://history", Some("Ctrl+H"), PopupAction::Navigate(HISTORY_PAGE_URL.to_string())),
            (IconId::Download, "İndirmeler", "anvil://downloads", Some("Ctrl+J"), PopupAction::Navigate(DOWNLOADS_PAGE_URL.to_string())),
            (IconId::Home, "Anasayfa", "anvil://home", Some("Alt+Home"), PopupAction::Navigate(self.settings.resolved_homepage_url())),
            (IconId::Star, "Yer İmleri Çubuğunu Göster / Gizle", "Üst çubuk altında yer imleri şeridi", Some("Ctrl+Shift+B"), PopupAction::ToggleShowBookmarksBar),
            (IconId::Pin, pin_title, "Sabitlenen sekme uyutulmaz ve başlangıçta korunur", Some("Alt+P"), PopupAction::TogglePinTab(focused)),
            (IconId::Lock, "Yeni Gizli Pencere", "İz bırakmayan oturum", Some("Ctrl+Shift+N"), PopupAction::OpenPrivateWindow),
            (IconId::Reload, "Sayfayı Yenile", "Mevcut sekmeyi yenile", Some("Ctrl+R"), PopupAction::ReloadTab(focused)),
            (IconId::Mute, "Sekme Sesini Aç / Kapat", "Susturmayı değiştir", Some("Alt+M"), PopupAction::ToggleMuteTab(focused)),
            (IconId::Sleep, "Pasif Sekmeleri Uyut", "Arka plan belleğini boşalt", None, PopupAction::SleepAllInactive),
            (IconId::Shield, "Kalkanı Aç / Kapat", "Adblock v2 genel anahtar", None, PopupAction::ToggleAdblockGlobal),
            (IconId::Split, "Geliştirici Araçları", "DevTools panelini aç", Some("F12"), PopupAction::OpenDevTools),
            (IconId::Camera, "Ekran Görüntüsü Al", "Sayfanın PNG görüntüsünü kaydet", Some("Ctrl+Shift+X"), PopupAction::TakeScreenshot),
            (IconId::Globe, "Klavye Kısayolları", "Tüm tarayıcı kısayolları rehberi", Some("Ctrl+/"), PopupAction::OpenShortcuts),
            (IconId::Reload, "Kapatılan Sekmeyi Geri Aç", "Son kapatılan sekme", Some("Ctrl+Shift+T"), PopupAction::ReopenClosedTab),
        ];
        for (icon, title, sub, badge, action) in builtins {
            if self.is_private
                && (title == "Şifre Kasası"
                    || matches!(
                        action,
                        PopupAction::ImportChromeAll | PopupAction::ToggleShowBookmarksBar
                    ))
            {
                continue;
            }
            if matches_q(title, sub) {
                items.push(CommandEntry {
                    icon,
                    title: title.to_string(),
                    subtitle: sub.to_string(),
                    badge: badge.map(str::to_string),
                    action,
                });
            }
        }

        let ws_meta: Vec<(WorkspaceId, String, usize)> = self
            .session
            .workspaces()
            .iter()
            .map(|w| (w.id, w.name.clone(), w.tabs.len()))
            .collect();
        items.extend(build_palette_parity_entries(
            &ws_meta,
            self.settings.theme,
            query,
        ));

        if !self.is_private && !q.is_empty() {
            if let Some(ref db) = self.db {
                if let Ok(rows) = db.autocomplete(query.trim(), 5) {
                    for row in rows {
                        let badge = match row.kind {
                            AutocompleteKind::Bookmark => "Yer İmi",
                            AutocompleteKind::History => "Geçmiş",
                        };
                        items.push(CommandEntry {
                            icon: if row.kind == AutocompleteKind::Bookmark {
                                IconId::Pin
                            } else {
                                IconId::Globe
                            },
                            title: if row.title.is_empty() {
                                row.url.clone()
                            } else {
                                row.title
                            },
                            subtitle: row.url.clone(),
                            badge: Some(badge.to_string()),
                            action: PopupAction::Navigate(row.url),
                        });
                    }
                }
            }
        }

        items.truncate(24);
        items
    }

    pub(super) fn command_palette_anchor_screen_rect(&self) -> Rect {
        let pw = scale_px(540, self.dpi_scale).min((self.client_w - 24).max(200));
        let client_x = ((self.client_w - pw) / 2).max(12);
        let client_y = scale_px(56, self.dpi_scale);
        client_rect_to_screen(self.hwnd, Rect::new(client_x, client_y, pw, 1))
    }

    pub(super) fn open_command_palette(&mut self) {
        if matches!(self.last_popover_kind, Some(PopupKind::CommandPalette))
            && self.popup_open_flag.get()
        {
            self.set_last_popover_kind(None);
            self.deferred_ops.push(DeferredWinOp::HidePopover);
            return;
        }
        self.command_palette_query.clear();
        let screen_rect = self.command_palette_anchor_screen_rect();
        let kind = PopupKind::CommandPalette;
        self.set_last_popover_kind(Some(kind.clone()));
        let data = self.build_popover_data(None, Vec::new(), false, false);
        self.deferred_ops.push(DeferredWinOp::ShowPopover {
            kind,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(super) fn build_tab_search_entries(
        &self,
        query: &str,
    ) -> (Vec<TabSearchOpenEntry>, Vec<TabSearchClosedEntry>) {
        let q = fold_tr_unicode(query.trim());
        let matches_q = |title: &str, url: &str, ws_name: &str| {
            q.is_empty()
                || fold_tr_unicode(title).contains(&q)
                || fold_tr_unicode(url).contains(&q)
                || fold_tr_unicode(ws_name).contains(&q)
        };
        let focused_id = self.session.focused_tab_id();
        let mut open = Vec::new();
        for ws in self.session.workspaces() {
            for tab in &ws.tabs {
                if matches_q(&tab.title, &tab.url, &ws.name) {
                    open.push(TabSearchOpenEntry {
                        tab_id: tab.id,
                        workspace_id: ws.id,
                        workspace_name: ws.name.clone(),
                        title: tab.title.clone(),
                        domain: extract_domain(&tab.url).unwrap_or_default(),
                        url: tab.url.clone(),
                        is_active: tab.id == focused_id,
                        is_sleeping: tab.lifecycle == TabLifecycleState::Sleeping,
                        playing_audio: tab.playing_audio,
                        muted: tab.muted,
                    });
                }
            }
        }
        let mut closed = Vec::new();
        for (idx, rec) in self.session.closed_tabs().iter().enumerate().rev() {
            if matches_q(&rec.title, &rec.url, "") {
                closed.push(TabSearchClosedEntry {
                    closed_index: idx,
                    title: rec.title.clone(),
                    domain: extract_domain(&rec.url).unwrap_or_default(),
                    url: rec.url.clone(),
                });
            }
        }
        (open, closed)
    }

    pub(super) fn build_media_hub_entries(&self) -> Vec<MediaHubEntry> {
        let mut out = Vec::new();
        for ws in self.session.workspaces() {
            for tab in &ws.tabs {
                if tab.playing_audio || tab.muted {
                    out.push(MediaHubEntry {
                        tab_id: tab.id,
                        workspace_id: ws.id,
                        workspace_name: ws.name.clone(),
                        title: tab.title.clone(),
                        domain: extract_domain(&tab.url).unwrap_or_default(),
                        playing_audio: tab.playing_audio,
                        muted: tab.muted,
                    });
                }
            }
        }
        out
    }

    pub(super) fn open_tab_search(&mut self) {
        if matches!(self.last_popover_kind, Some(PopupKind::TabSearch { .. }))
            && self.popup_open_flag.get()
        {
            self.set_last_popover_kind(None);
            self.deferred_ops.push(DeferredWinOp::HidePopover);
            return;
        }
        self.tab_search_query.clear();
        let screen_rect = self.command_palette_anchor_screen_rect();
        let kind = PopupKind::TabSearch {
            query: String::new(),
        };
        self.set_last_popover_kind(Some(kind.clone()));
        let data = self.build_popover_data(None, Vec::new(), false, false);
        self.deferred_ops.push(DeferredWinOp::ShowPopover {
            kind,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(super) fn tab_switcher_anchor_screen_rect(&self, kind: &PopupKind) -> Rect {
        let dummy = PopoverData::default();
        let (pw, ph) = crate::ui::popups::popover_preferred_size(kind, &dummy, self.dpi_scale);
        let client_x = ((self.client_w - pw) / 2).max(12);
        let client_y = ((self.client_h - ph) / 2).max(24);
        client_rect_to_screen(self.hwnd, Rect::new(client_x, client_y - 5, pw.max(1), 1))
    }

    pub(super) fn step_mru_tab_switcher(&mut self, delta: isize) {
        let ctrl_held = unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } < 0;
        if self.popup_open_flag.get() {
            if let Some(PopupKind::TabSwitcher { items, selected }) = self.last_popover_kind.clone()
            {
                if !items.is_empty() {
                    let live_sel = with_ctx(self.hwnd, |ctx| {
                        ctx.popup_host.current_tab_switcher_selected()
                    })
                    .flatten()
                    .filter(|&i| i < items.len())
                    .unwrap_or(selected);
                    let len = items.len() as isize;
                    let next_sel = (live_sel as isize + delta).rem_euclid(len) as usize;
                    if !ctrl_held {
                        let target_id = items[next_sel].tab_id;
                        self.set_last_popover_kind(None);
                        self.deferred_ops.push(DeferredWinOp::HidePopover);
                        self.activate_tab_by_id(target_id);
                        return;
                    }
                    let next_kind = PopupKind::TabSwitcher {
                        items,
                        selected: next_sel,
                    };
                    self.set_last_popover_kind(Some(next_kind.clone()));
                    let data = self.build_popover_data(None, Vec::new(), false, false);
                    self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                        only_kind: Some(next_kind),
                        data,
                        theme_id: self.settings.theme,
                        dpi_scale: self.dpi_scale,
                    });
                    self.deferred_ops.push(DeferredWinOp::ArmTabSwitcherCtrlTimer);
                    return;
                }
            }
        }
        let mru_ids = self.session.mru_tab_ids(false);
        if mru_ids.len() < 2 {
            self.cycle_tab(delta);
            return;
        }
        let items: Vec<TabSwitcherEntry> = mru_ids
            .into_iter()
            .filter_map(|tid| {
                let tab = self.session.tab(tid)?;
                let preview_path = if self.is_private {
                    None
                } else {
                    tab.preview_path.as_ref().map(PathBuf::from)
                };
                Some(TabSwitcherEntry {
                    tab_id: tab.id,
                    title: tab.title.clone(),
                    domain: extract_domain(&tab.url).unwrap_or_default(),
                    is_sleeping: tab.lifecycle == TabLifecycleState::Sleeping,
                    playing_audio: tab.playing_audio,
                    muted: tab.muted,
                    preview_path,
                })
            })
            .collect();
        if items.len() < 2 {
            self.cycle_tab(delta);
            return;
        }
        let selected = if delta >= 0 {
            1 % items.len()
        } else {
            items.len() - 1
        };
        if !ctrl_held {
            let target_id = items[selected].tab_id;
            self.deferred_ops
                .push(DeferredWinOp::CancelTabSwitcherCtrlTimer);
            self.activate_tab_by_id(target_id);
            return;
        }
        let kind = PopupKind::TabSwitcher { items, selected };
        let screen_rect = self.tab_switcher_anchor_screen_rect(&kind);
        self.set_last_popover_kind(Some(kind.clone()));
        let data = self.build_popover_data(None, Vec::new(), false, false);
        self.deferred_ops.push(DeferredWinOp::ShowPopover {
            kind,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
        self.deferred_ops.push(DeferredWinOp::ArmTabSwitcherCtrlTimer);
    }

    pub(super) fn commit_tab_switcher(&mut self, override_tab_id: Option<TabId>) -> bool {
        let target = if let Some(PopupKind::TabSwitcher { items, selected }) =
            self.last_popover_kind.take()
        {
            override_tab_id.or_else(|| {
                items
                    .get(selected)
                    .or_else(|| items.first())
                    .map(|e| e.tab_id)
            })
        } else {
            return false;
        };
        self.deferred_ops
            .push(DeferredWinOp::CancelTabSwitcherCtrlTimer);
        self.deferred_ops.push(DeferredWinOp::HidePopover);
        if let Some(tid) = target {
            self.activate_tab_by_id(tid);
        }
        true
    }

    pub(super) fn cancel_tab_switcher_if_open(&mut self) -> bool {
        if matches!(self.last_popover_kind, Some(PopupKind::TabSwitcher { .. })) {
            self.set_last_popover_kind(None);
            self.deferred_ops.push(DeferredWinOp::HidePopover);
            true
        } else {
            false
        }
    }

    pub(crate) fn on_media_hub_clicked(&mut self, anchor: Rect) {
        self.pending_hover = None;
        self.deferred_ops
            .push(DeferredWinOp::CancelHoverTimerAndHide);
        let screen_rect = client_rect_to_screen(self.hwnd, anchor);
        let kind = PopupKind::MediaHubPopover;
        self.set_last_popover_kind(Some(kind.clone()));
        let data = self.build_popover_data(None, Vec::new(), false, false);
        self.deferred_ops.push(DeferredWinOp::TogglePopover {
            kind,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(crate) fn on_tab_group_context_menu(&mut self, group_id: u64, anchor: Rect) {
        let Some(grp_name) = self
            .session
            .group_by_id(group_id)
            .map(|g| g.name.clone())
        else {
            return;
        };
        self.pending_hover = None;
        self.deferred_ops
            .push(DeferredWinOp::CancelHoverTimerAndHide);
        let screen_rect = client_rect_to_screen(self.hwnd, anchor);
        let kind = PopupKind::TabGroupContextMenu {
            group_id,
            renaming: false,
            name_draft: grp_name,
        };
        self.set_last_popover_kind(Some(kind.clone()));
        let data = self.build_popover_data(None, Vec::new(), false, false);
        self.deferred_ops.push(DeferredWinOp::ShowPopover {
            kind,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(super) fn run_find_in_tab(
        &mut self,
        tab_id: TabId,
        query: &str,
        forward: bool,
        case_sensitive: bool,
        is_incremental: bool,
    ) {
        self.webview
            .find_in_page_counted(tab_id, query, !forward, case_sensitive, is_incremental);
    }

    pub(super) fn trigger_find_step(&mut self, forward: bool) {
        if !self.find_visible_flag.get() {
            self.on_find_bar_requested();
            return;
        }
        let focused = self.session.focused_tab_id();
        let (query, cs) = with_ctx(self.hwnd, |ctx| {
            (
                ctx.popup_host.find_query_text(),
                ctx.popup_host.find_case_sensitive(),
            )
        })
        .unwrap_or_default();
        if !query.is_empty() {
            self.run_find_in_tab(focused, &query, forward, cs, false);
        }
    }

    pub(super) fn close_find_bar(&mut self) {
        let focused = self.session.focused_tab_id();
        self.webview.find_in_page(focused, "", true);
        if self
            .session
            .tab(focused)
            .is_some_and(|t| t.lifecycle != TabLifecycleState::Sleeping)
        {
            self.webview.execute_script(
                focused,
                crate::platform::webview::build_clear_find_highlights_js(),
            );
        }
        self.deferred_ops.push(DeferredWinOp::HideFindBar {
            focus_webview: Some(focused),
        });
    }

    pub(super) fn start_adblock_refresh_background(&mut self) {
        if self.adblock_refreshing {
            return;
        }
        self.adblock_refreshing = true;
        self.adblock_refresh_status = Some("Filtre listeleri indiriliyor...".to_string());
        self.refresh_settings_popover();
        self.patch_open_settings_tabs(serde_json::json!({
            "adblock_refreshing": true,
            "adblock_refresh_status": "Filtre listeleri indiriliyor...",
        }));

        let filters_dir = self.paths.filters_dir();
        let custom_rules = self.settings.custom_adblock_rules.clone();
        let adblock_arc = Arc::clone(&self.adblock_shared);
        let tx = self.adblock_refresh_tx.clone();
        let alive = Arc::clone(&self.window_alive);
        let raw_hwnd = self.hwnd.0 as isize;
        std::thread::spawn(move || {
            // Build and persist refreshed engine completely off-lock without deserializing the
            // old `engine.dat` first, and compile custom rules once on the background thread.
            let mut fresh = AdblockService::new_empty();
            let result = fresh.refresh_online_lists(&filters_dir);
            if result.is_ok() {
                fresh.apply_custom_rules(&custom_rules);
                let next_arc = Arc::new(fresh);
                if let Ok(mut guard) = adblock_arc.write() {
                    *guard = next_arc;
                }
            }
            let _ = tx.send((result, custom_rules));
            if alive.load(Ordering::Acquire) {
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(raw_hwnd as *mut _)),
                        WM_APP_ADBLOCK_REFRESH_DONE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        });
    }

    pub(super) fn drain_adblock_refresh(&mut self) {
        let mut updated = false;
        while let Ok((res, applied_custom_rules)) = self.adblock_refresh_rx.try_recv() {
            self.adblock_refreshing = false;
            self.adblock_refresh_status = Some(match res {
                Ok(outcome) => {
                    self.adblock_fail_count = 0;
                    self.adblock_backoff_until = None;
                    // Only re-compile custom rules if the user modified them while the background
                    // refresh was in flight; compile off-lock and swap the Arc pointer in ~10ns.
                    if self.settings.custom_adblock_rules != applied_custom_rules {
                        let current = self
                            .adblock_shared
                            .read()
                            .ok()
                            .map(|g| Arc::clone(&g));
                        if let Some(cur) = current {
                            let updated = Arc::new(
                                cur.with_custom_rules(&self.settings.custom_adblock_rules),
                            );
                            if let Ok(mut guard) = self.adblock_shared.write() {
                                *guard = updated;
                            }
                        }
                    }
                    self.settings.last_adblock_update_secs = now_epoch_secs();
                    self.save_settings_if_normal();
                    if let Some(warn) = outcome.warning {
                        format!("Güncellendi ({} kural) — {warn}", outcome.rule_count)
                    } else {
                        format!("Güncellendi ({} kural)", outcome.rule_count)
                    }
                }
                Err(err) => {
                    self.adblock_fail_count = self.adblock_fail_count.saturating_add(1);
                    let delay_secs = match self.adblock_fail_count {
                        1 => 15 * 60,
                        2 => 60 * 60,
                        _ => 6 * 60 * 60,
                    };
                    self.adblock_backoff_until =
                        Some(Instant::now() + Duration::from_secs(delay_secs));
                    let short: String = err.chars().take(160).collect();
                    format!("Hata: {short}")
                }
            });
            updated = true;
        }
        if updated {
            self.webview.sync_adblock_scripts();
            self.refresh_settings_popover();
            self.patch_open_settings_tabs(serde_json::json!({
                "adblock_refreshing": self.adblock_refreshing,
                "adblock_refresh_status": self.adblock_refresh_status.as_deref().unwrap_or(""),
            }));
        }
    }

    pub(super) fn update_ui_fields(&self) -> (String, Option<String>, bool) {
        match &self.update_state {
            UpdateUiState::Idle => ("Sürüm kontrol edilmedi".to_string(), None, false),
            UpdateUiState::Checking => ("Denetleniyor...".to_string(), None, true),
            UpdateUiState::UpToDate => (
                "Güncel sürümü kullanıyorsunuz".to_string(),
                None,
                false,
            ),
            UpdateUiState::Available(info) => (
                format!("Yeni sürüm hazır: v{}", info.version),
                Some(info.version.clone()),
                false,
            ),
            UpdateUiState::Downloading { info, percent } => {
                let msg = if let Some(p) = percent {
                    format!("İndiriliyor... %{p}")
                } else {
                    "İndiriliyor ve doğrulanıyor...".to_string()
                };
                (msg, Some(info.version.clone()), true)
            }
            UpdateUiState::InstalledPortable { authenticode_signed } => {
                let msg = if *authenticode_signed {
                    "Güncellendi (Authenticode + SHA-256) — yeniden başlatın"
                } else {
                    "Güncellendi (SHA-256 doğrulandı) — yeniden başlatın"
                };
                (msg.to_string(), None, false)
            }
            UpdateUiState::Error(msg) => (format!("Hata: {msg}"), None, false),
        }
    }

    pub(super) fn restart_browser_after_update(&mut self) {
        self.updating_shutdown = true;
        self.settings.restore_once_after_update = true;
        self.save_state_sync_on_exit();
        broadcast_prepare_update_close(self.hwnd);
        super::request_relaunch_on_exit();
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }

    pub(super) fn make_update_waker(&self) -> Arc<dyn Fn() + Send + Sync> {
        let alive = Arc::clone(&self.window_alive);
        let raw_hwnd = self.hwnd.0 as isize;
        Arc::new(move || {
            if alive.load(Ordering::Acquire) {
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(raw_hwnd as *mut _)),
                        WM_APP_UPDATE_EVENT,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        })
    }

    pub(super) fn active_settings_kind(&self) -> Option<PopupKind> {
        match self.last_popover_kind {
            Some(PopupKind::SettingsDrawer(cat)) => Some(PopupKind::SettingsDrawer(cat)),
            _ => None,
        }
    }

    pub(super) fn refresh_settings_popover(&mut self) {
        let only_kind = self
            .active_settings_kind()
            .unwrap_or(PopupKind::SettingsDrawer(SettingsCategory::General));
        let include_passwords =
            matches!(only_kind, PopupKind::SettingsDrawer(SettingsCategory::Passwords));
        let data = self.build_popover_data(None, Vec::new(), false, include_passwords);
        self.deferred_ops.push(DeferredWinOp::RefreshPopover {
            only_kind: Some(only_kind),
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(super) fn refresh_passwords_popover(&mut self) {
        let data = self.build_popover_data(None, Vec::new(), false, true);
        self.deferred_ops.push(DeferredWinOp::RefreshPopover {
            only_kind: Some(PopupKind::PasswordsPopover),
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(super) fn settings_anchor_screen_rect(&self) -> Rect {
        if !self.last_settings_anchor.is_empty() {
            return self.last_settings_anchor;
        }
        let client = if !self.layout.settings_btn.is_empty() {
            self.layout.settings_btn
        } else if !self.layout.menu_btn.is_empty() {
            self.layout.menu_btn
        } else {
            Rect::new(self.client_w - 40, 36, 32, 28)
        };
        client_rect_to_screen(self.hwnd, client)
    }

    pub(super) fn start_update_check(&mut self, silent: bool) {
        if matches!(
            self.update_state,
            UpdateUiState::Checking | UpdateUiState::Downloading { .. }
        ) {
            return;
        }
        self.update_check_silent = silent;
        self.update_state = UpdateUiState::Checking;
        self.refresh_settings_popover();
        let upd_patch = self.build_update_patch_json();
        self.patch_open_settings_tabs(upd_patch);
        updater::check_for_updates_async(self.update_tx.clone(), self.make_update_waker());
    }

    pub(super) fn open_update_release_page(&mut self) {
        let url = match &self.update_state {
            UpdateUiState::Available(info) | UpdateUiState::Downloading { info, .. } => {
                Some(info.html_url.clone())
            }
            _ => None,
        };
        if let Some(html_url) = url {
            self.set_last_popover_kind(None);
            self.deferred_ops.push(DeferredWinOp::HidePopover);
            self.open_new_tab(html_url);
        }
    }

    pub(super) fn start_update_install(&mut self) {
        let info = match &self.update_state {
            UpdateUiState::Available(info) => info.clone(),
            _ => return,
        };
        let has_sha256 = info
            .expected_sha256
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty());
        if let Some(download_url) = info.download_url.clone().filter(|_| has_sha256) {
            let is_setup = info.is_setup_installer;
            let expected_sha256 = info.expected_sha256.clone();
            let owner_hwnd = self.hwnd.0 as isize;
            self.update_cancel = Arc::new(AtomicBool::new(false));
            self.update_check_silent = false;
            self.update_state = UpdateUiState::Downloading {
                info,
                percent: Some(0),
            };
            self.refresh_settings_popover();
            let upd_patch = self.build_update_patch_json();
            self.patch_open_settings_tabs(upd_patch);
            updater::download_and_apply_update_cancellable(
                download_url,
                is_setup,
                expected_sha256,
                owner_hwnd,
                Arc::clone(&self.update_cancel),
                self.update_tx.clone(),
                self.make_update_waker(),
            );
        } else {
            let url = info.html_url;
            self.set_last_popover_kind(None);
            self.deferred_ops.push(DeferredWinOp::HidePopover);
            self.open_new_tab(url);
        }
    }

    pub(super) fn drain_update_events(&mut self) {
        let mut updated = false;
        let mut refresh_settings_page = false;
        while let Ok(ev) = self.update_rx.try_recv() {
            match ev {
                UpdateEvent::UpToDate => {
                    self.update_check_silent = false;
                    self.settings.last_update_check_secs = now_epoch_secs();
                    self.save_settings_if_normal();
                    self.update_state = UpdateUiState::UpToDate;
                    updated = true;
                    refresh_settings_page = true;
                }
                UpdateEvent::Available(info) => {
                    self.update_check_silent = false;
                    self.settings.last_update_check_secs = now_epoch_secs();
                    self.save_settings_if_normal();
                    self.update_state = UpdateUiState::Available(info);
                    updated = true;
                    refresh_settings_page = true;
                }
                UpdateEvent::Error(err) => {
                    if self.update_check_silent {
                        self.update_state = UpdateUiState::Idle;
                    } else {
                        let clean: String = err.split_whitespace().collect::<Vec<_>>().join(" ");
                        self.update_state = UpdateUiState::Error(clean);
                    }
                    self.update_check_silent = false;
                    updated = true;
                    refresh_settings_page = true;
                }
                UpdateEvent::DownloadProgress {
                    bytes_received,
                    total_bytes,
                } => {
                    if let UpdateUiState::Downloading {
                        ref mut percent, ..
                    } = self.update_state
                    {
                        let next_pct = total_bytes.filter(|&t| t > 0).map(|t| {
                            ((bytes_received.saturating_mul(100)) / t).min(100) as u8
                        });
                        if next_pct != *percent {
                            *percent = next_pct;
                            updated = true;
                            if next_pct == Some(100)
                                || self
                                    .last_update_dom_push
                                    .is_none_or(|t| t.elapsed() >= Duration::from_millis(250))
                            {
                                refresh_settings_page = true;
                                self.last_update_dom_push = Some(Instant::now());
                            }
                        }
                    }
                }
                UpdateEvent::DownloadError(err) => {
                    self.update_check_silent = false;
                    let clean: String = err.split_whitespace().collect::<Vec<_>>().join(" ");
                    self.update_state = UpdateUiState::Error(clean);
                    updated = true;
                    refresh_settings_page = true;
                }
                UpdateEvent::InstallerLaunched { .. } => {
                    self.updating_shutdown = true;
                    self.settings.restore_once_after_update = true;
                    self.save_state_sync_on_exit();
                    broadcast_prepare_update_close(self.hwnd);
                    unsafe {
                        let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                    return;
                }
                UpdateEvent::DownloadFinished {
                    path: _,
                    authenticode_signed,
                } => {
                    self.update_check_silent = false;
                    self.update_state = UpdateUiState::InstalledPortable {
                        authenticode_signed,
                    };
                    updated = true;
                    refresh_settings_page = true;
                }
            }
        }
        if updated {
            self.refresh_settings_popover();
        }
        if refresh_settings_page {
            let upd_patch = self.build_update_patch_json();
            self.patch_open_settings_tabs(upd_patch);
        }
    }

    pub(super) fn drain_popup_actions(&mut self) {
        let mut actions = Vec::new();
        while let Ok(action) = self.popup_action_rx.try_recv() {
            actions.push(action);
        }
        for action in actions {
            self.handle_popup_action(action);
        }
    }

    pub(super) fn handle_popup_action(&mut self, action: PopupAction) {
        match action {
            PopupAction::SelectTheme(theme_id) => {
                self.set_theme(theme_id);
                let include_lib = matches!(
                    self.last_popover_kind,
                    Some(PopupKind::LibraryDrawer(_))
                );
                let include_pw = matches!(
                    self.last_popover_kind,
                    Some(
                        PopupKind::PasswordsPopover
                            | PopupKind::SettingsDrawer(SettingsCategory::Passwords)
                    )
                );
                let data = self.build_popover_data(None, Vec::new(), include_lib, include_pw);
                self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                    only_kind: None,
                    data,
                    theme_id,
                    dpi_scale: self.dpi_scale,
                });
                self.deferred_ops.push(DeferredWinOp::ApplyThemeToFindBar {
                    theme_id,
                    dpi_scale: self.dpi_scale,
                });
            }
            PopupAction::ToggleAdblockSite(domain) => {
                let focused = self.session.focused_tab_id();
                let page_url = self
                    .session
                    .tab(focused)
                    .map(|t| t.url.clone())
                    .unwrap_or_default();
                toggle_adblock_paused_domain(
                    &mut self.settings.adblock_paused_domains,
                    &page_url,
                    &domain,
                );
                let next_paused = Arc::new(self.settings.adblock_paused_domains.clone());
                if let Ok(mut guard) = self.paused_domains_shared.write() {
                    *guard = next_paused;
                }
                self.webview.sync_adblock_scripts();
                self.save_settings_if_normal();
                self.webview.reload(focused);
                self.invalidate();
                let data = self.build_popover_data(None, Vec::new(), false, false);
                self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                    only_kind: Some(PopupKind::ShieldMenu),
                    data,
                    theme_id: self.settings.theme,
                    dpi_scale: self.dpi_scale,
                });
                let paused: Vec<String> = self.settings.adblock_paused_domains.iter().cloned().collect();
                self.patch_open_settings_tabs(serde_json::json!({
                    "adblock_paused_domains": paused,
                }));
            }
            PopupAction::ToggleAdblockGlobal => {
                self.settings.adblock_enabled = !self.settings.adblock_enabled;
                self.adblock_enabled_shared
                    .store(self.settings.adblock_enabled, Ordering::Release);
                self.webview.sync_adblock_scripts();
                self.save_settings_if_normal();
                let focused = self.session.focused_tab_id();
                self.webview.reload(focused);
                self.invalidate();
                let data = self.build_popover_data(None, Vec::new(), false, false);
                self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                    only_kind: Some(PopupKind::ShieldMenu),
                    data,
                    theme_id: self.settings.theme,
                    dpi_scale: self.dpi_scale,
                });
                self.patch_open_settings_tabs(serde_json::json!({
                    "toggles": { "adblock_enabled": self.settings.adblock_enabled },
                }));
            }
            PopupAction::RefreshAdblockLists => self.start_adblock_refresh_background(),
            PopupAction::ClearSiteCookies(host) => {
                let ok = self.webview.clear_cookies_for_host(&host);
                if ok {
                    self.show_toast("Site çerezleri temizlendi");
                } else {
                    self.show_toast("Site çerezleri temizlenemedi");
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::ToggleForceDarkDomain(host) => {
                let enabled = self.settings.toggle_force_dark_domain(&host);
                self.save_settings_if_normal();
                self.webview
                    .set_force_dark_domains(self.settings.force_dark_domains.clone());
                let focused = self.session.focused_tab_id();
                self.webview.apply_force_dark_to_tab(focused, enabled);
                if enabled {
                    self.show_toast("Zorunlu karanlık mod etkinleştirildi");
                } else {
                    self.show_toast("Zorunlu karanlık mod kapatıldı");
                }
                let data = self.build_popover_data(None, Vec::new(), false, false);
                self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                    only_kind: Some(PopupKind::SiteInfoPopover),
                    data,
                    theme_id: self.settings.theme,
                    dpi_scale: self.dpi_scale,
                });
            }
            PopupAction::SetSitePermission {
                origin,
                permission,
                state,
            } => {
                match state {
                    Some(allowed) => {
                        self.settings
                            .site_permissions
                            .entry(origin.clone())
                            .or_default()
                            .insert(permission.clone(), allowed);
                        self.webview
                            .set_site_permission(&origin, &permission, Some(allowed));
                        if !self.is_private {
                            self.webview
                                .set_profile_permission_state(&origin, &permission, allowed);
                        }
                    }
                    None => {
                        if let Some(map) = self.settings.site_permissions.get_mut(&origin) {
                            map.remove(&permission);
                            if map.is_empty() {
                                self.settings.site_permissions.remove(&origin);
                            }
                        }
                        self.seen_permissions
                            .remove(&(origin.clone(), permission.clone()));
                        self.webview.set_site_permission(&origin, &permission, None);
                        if !self.is_private {
                            self.webview.reset_profile_permission(&origin, &permission);
                        }
                    }
                }
                self.save_settings_if_normal();
                if !self.is_private {
                    let patch = self.build_site_permissions_patch_json();
                    self.patch_open_settings_tabs(patch);
                }
                let data = self.build_popover_data(None, Vec::new(), false, false);
                self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                    only_kind: Some(PopupKind::SiteInfoPopover),
                    data,
                    theme_id: self.settings.theme,
                    dpi_scale: self.dpi_scale,
                });
            }
            PopupAction::ZoomStep(delta_pct) => {
                self.adjust_zoom(Some(f64::from(delta_pct) / 100.0));
                let data = self.build_popover_data(None, Vec::new(), false, false);
                self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                    only_kind: Some(PopupKind::ZoomPopover),
                    data,
                    theme_id: self.settings.theme,
                    dpi_scale: self.dpi_scale,
                });
            }
            PopupAction::ZoomReset => {
                self.adjust_zoom(None);
                let refresh_kind = match self.last_popover_kind {
                    Some(PopupKind::ZoomPopover) => Some(PopupKind::ZoomPopover),
                    Some(PopupKind::SiteInfoPopover) => Some(PopupKind::SiteInfoPopover),
                    _ => None,
                };
                if let Some(kind) = refresh_kind {
                    let data = self.build_popover_data(None, Vec::new(), false, false);
                    self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                        only_kind: Some(kind),
                        data,
                        theme_id: self.settings.theme,
                        dpi_scale: self.dpi_scale,
                    });
                }
            }
            PopupAction::CheckForUpdates => self.start_update_check(false),
            PopupAction::InstallUpdate => self.start_update_install(),
            PopupAction::OpenReleasePage => self.open_update_release_page(),
            PopupAction::RestartBrowser => self.restart_browser_after_update(),
            PopupAction::SleepAllInactive => {
                let due = self
                    .sleep
                    .sleep_all_inactive_now(&self.session, &self.settings);
                for tab_id in due {
                    let preview = self.preview_path_for(tab_id);
                    self.webview.prepare_and_sleep_tab(tab_id, preview, true);
                }
                self.request_ram_sample();
                self.invalidate();
                let data = self.build_popover_data(None, Vec::new(), false, false);
                self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                    only_kind: Some(PopupKind::RamMenu),
                    data,
                    theme_id: self.settings.theme,
                    dpi_scale: self.dpi_scale,
                });
            }
            PopupAction::TogglePinTab(tab_id) => {
                self.toggle_pin_tab(tab_id);
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::ToggleMuteTab(tab_id) => {
                let keep_media_hub =
                    matches!(self.last_popover_kind, Some(PopupKind::MediaHubPopover));
                self.toggle_mute_tab(tab_id);
                if !keep_media_hub {
                    self.set_last_popover_kind(None);
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                }
            }
            PopupAction::ReloadTab(tab_id) => {
                self.reload_tab_by_id(tab_id, false);
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::CopyTabUrl(tab_id) => {
                if let Some(url) = self.session.tab(tab_id).map(|t| t.url.clone()) {
                    let _ = copy_text_to_clipboard_plain(self.hwnd, &url);
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::CopyCleanTabUrl(tab_id) => {
                self.copy_clean_url_for_tab(tab_id);
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::BookmarkTab(tab_id) => {
                self.toggle_bookmark_for_tab(tab_id);
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::CloseTabsToRight(tab_id) => {
                self.close_tabs_to_right(tab_id);
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::CloseOtherTabs(tab_id) => {
                self.close_other_tabs(tab_id);
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::ReopenClosedTab => {
                self.reopen_closed_tab();
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::OpenCommandPalette => {
                self.open_command_palette();
            }
            PopupAction::OpenTabSearch => {
                self.open_tab_search();
            }
            PopupAction::TabSearchQuery(query) => {
                self.tab_search_query = query.clone();
                let kind = PopupKind::TabSearch { query };
                self.set_last_popover_kind(Some(kind.clone()));
                let data = self.build_popover_data(None, Vec::new(), false, false);
                self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                    only_kind: Some(kind),
                    data,
                    theme_id: self.settings.theme,
                    dpi_scale: self.dpi_scale,
                });
            }
            PopupAction::CloseTabFromSearch(tab_id) => {
                self.close_tab_by_id_ex(tab_id, false, false);
                let kind = PopupKind::TabSearch {
                    query: self.tab_search_query.clone(),
                };
                self.set_last_popover_kind(Some(kind.clone()));
                let data = self.build_popover_data(None, Vec::new(), false, false);
                self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                    only_kind: Some(kind),
                    data,
                    theme_id: self.settings.theme,
                    dpi_scale: self.dpi_scale,
                });
            }
            PopupAction::ReopenClosedTabAt(index) => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.reopen_closed_tab_at(index);
            }
            PopupAction::TabSwitcherSelect(idx) => {
                if let Some(PopupKind::TabSwitcher {
                    ref items,
                    ref mut selected,
                }) = self.last_popover_kind
                {
                    if idx < items.len() {
                        *selected = idx;
                    }
                }
            }
            PopupAction::ToggleReaderMode => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.toggle_reader_mode();
            }
            PopupAction::FocusMediaTab(ws_id, tab_id) => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                if self.session.active_workspace_id() != ws_id {
                    self.switch_workspace_by_id(ws_id);
                }
                self.activate_tab_by_id(tab_id);
            }
            PopupAction::ToggleMediaPlayback(tab_id) => {
                self.webview.toggle_media_playback(tab_id);
            }
            PopupAction::RequestMediaPip(tab_id) => {
                self.webview.request_picture_in_picture(tab_id);
                self.show_toast("Resim İçinde Resim (PiP) istendi");
            }
            PopupAction::FillUrlEdit(text) => {
                self.deferred_ops
                    .push(DeferredWinOp::SetUrlEditTextAndFocusEnd(text));
            }
            PopupAction::AddTabToNewGroup(tab_id) => {
                let next_idx = self.session.active_workspace_groups().len() + 1;
                let color_all = crate::session::TabGroupColor::all();
                let color = color_all[(next_idx - 1) % color_all.len()];
                let name = format!("Grup {next_idx}");
                if self.session.create_tab_group(tab_id, name, color).is_some() {
                    self.session_dirty = true;
                    self.sync_layout_and_views();
                    self.sync_active_tab_indicator_target(false);
                    self.invalidate();
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::SetTabGroup(tab_id, group_id) => {
                if self.session.set_tab_group(tab_id, group_id) {
                    self.session_dirty = true;
                    self.sync_layout_and_views();
                    self.sync_active_tab_indicator_target(false);
                    self.invalidate();
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::BeginRenameTabGroup(group_id) => {
                if let Some(name) = self.session.group_by_id(group_id).map(|g| g.name.clone()) {
                    let kind = PopupKind::TabGroupContextMenu {
                        group_id,
                        renaming: true,
                        name_draft: name,
                    };
                    self.set_last_popover_kind(Some(kind.clone()));
                    let data = self.build_popover_data(None, Vec::new(), false, false);
                    self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                        only_kind: Some(kind),
                        data,
                        theme_id: self.settings.theme,
                        dpi_scale: self.dpi_scale,
                    });
                }
            }
            PopupAction::TabGroupRenameInput(draft) => {
                if let Some(PopupKind::TabGroupContextMenu {
                    group_id,
                    renaming: true,
                    ..
                }) = self.last_popover_kind
                {
                    let kind = PopupKind::TabGroupContextMenu {
                        group_id,
                        renaming: true,
                        name_draft: draft,
                    };
                    self.set_last_popover_kind(Some(kind.clone()));
                    let data = self.build_popover_data(None, Vec::new(), false, false);
                    self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                        only_kind: Some(kind),
                        data,
                        theme_id: self.settings.theme,
                        dpi_scale: self.dpi_scale,
                    });
                }
            }
            PopupAction::RenameTabGroup(group_id, name) => {
                if self.session.rename_tab_group(group_id, name) {
                    self.session_dirty = true;
                    self.sync_layout_and_views();
                    self.invalidate();
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::CycleTabGroupColor(group_id) => {
                if let Some(next_col) = self.session.group_by_id(group_id).map(|g| g.color.next()) {
                    if self.session.recolor_tab_group(group_id, next_col) {
                        self.session_dirty = true;
                        self.invalidate();
                        let name = self
                            .session
                            .group_by_id(group_id)
                            .map(|g| g.name.clone())
                            .unwrap_or_default();
                        let kind = PopupKind::TabGroupContextMenu {
                            group_id,
                            renaming: false,
                            name_draft: name,
                        };
                        self.set_last_popover_kind(Some(kind.clone()));
                        let data = self.build_popover_data(None, Vec::new(), false, false);
                        self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                            only_kind: Some(kind),
                            data,
                            theme_id: self.settings.theme,
                            dpi_scale: self.dpi_scale,
                        });
                    }
                }
            }
            PopupAction::SetTabGroupColor(group_id, color) => {
                if self.session.recolor_tab_group(group_id, color) {
                    self.session_dirty = true;
                    self.invalidate();
                    let name = self
                        .session
                        .group_by_id(group_id)
                        .map(|g| g.name.clone())
                        .unwrap_or_default();
                    let kind = PopupKind::TabGroupContextMenu {
                        group_id,
                        renaming: false,
                        name_draft: name,
                    };
                    self.set_last_popover_kind(Some(kind.clone()));
                    let data = self.build_popover_data(None, Vec::new(), false, false);
                    self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                        only_kind: Some(kind),
                        data,
                        theme_id: self.settings.theme,
                        dpi_scale: self.dpi_scale,
                    });
                }
            }
            PopupAction::SleepTabGroup(group_id) => {
                let tab_ids = self.session.tabs_in_group(group_id);
                let visible = self.session.visible_tab_ids();
                let mut slept = 0usize;
                for tid in tab_ids {
                    if !visible.contains(&tid) && self.sleep.sleep_tab_now(&self.session, tid) {
                        let preview = self.preview_path_for(tid);
                        self.webview.prepare_and_sleep_tab(tid, preview, true);
                        slept += 1;
                    }
                }
                if slept > 0 {
                    self.request_ram_sample();
                    self.show_toast(format!("{slept} sekme uyutuldu"));
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.invalidate();
            }
            PopupAction::UngroupTabGroup(group_id) => {
                if self.session.ungroup_tab_group(group_id) > 0 {
                    self.session_dirty = true;
                    self.sync_layout_and_views();
                    self.sync_active_tab_indicator_target(false);
                    self.invalidate();
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::CloseTabGroup(group_id) => {
                let tab_ids = self.session.tabs_in_group(group_id);
                for tid in tab_ids {
                    self.close_tab_by_id_ex(tid, false, false);
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::CloseDuplicateTabs => {
                let dups = self.session.find_duplicate_tab_ids();
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                if dups.is_empty() {
                    self.show_toast("Yinelenen sekme bulunamadı");
                } else {
                    let count = dups.len();
                    for tid in dups {
                        self.close_tab_by_id_ex(tid, false, false);
                    }
                    self.show_toast(format!("{count} yinelenen sekme kapatıldı"));
                }
            }
            PopupAction::OpenShortcuts => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.open_shortcuts_section();
            }
            PopupAction::CommandPaletteQuery(query) => {
                self.command_palette_query = query;
                let data = self.build_popover_data(None, Vec::new(), false, false);
                self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                    only_kind: Some(PopupKind::CommandPalette),
                    data,
                    theme_id: self.settings.theme,
                    dpi_scale: self.dpi_scale,
                });
            }
            PopupAction::SleepTabNow(tab_id) => {
                if self.sleep.sleep_tab_now(&self.session, tab_id) {
                    let preview = self.preview_path_for(tab_id);
                    self.webview.prepare_and_sleep_tab(tab_id, preview, true);
                    self.request_ram_sample();
                }
                if matches!(self.last_popover_kind, Some(PopupKind::RamMenu)) {
                    let data = self.build_popover_data(None, Vec::new(), false, false);
                    self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                        only_kind: Some(PopupKind::RamMenu),
                        data,
                        theme_id: self.settings.theme,
                        dpi_scale: self.dpi_scale,
                    });
                } else {
                    self.set_last_popover_kind(None);
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                }
                self.invalidate();
            }
            PopupAction::OpenTabInSplit(tab_id) => {
                let now_ms = now_epoch_ms();
                let old_visible = self.session.visible_tab_ids();
                self.capture_visible_previews(&old_visible);
                if self.session.open_tab_in_split(tab_id, now_ms) {
                    self.session_dirty = true;
                    let new_visible = self.session.visible_tab_ids();
                    for prev_id in old_visible {
                        if !new_visible.contains(&prev_id) {
                            self.webview.set_tab_visible(prev_id, false, true);
                        }
                    }
                    self.sync_layout_and_views();
                    self.ensure_visible_tabs_mounted();
                    self.sync_url_display();
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.invalidate();
            }
            PopupAction::MoveTabToNewWindow(tab_id) => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.detach_tab_to_new_window(tab_id, None);
            }
            PopupAction::MergeTabToOtherWindow(tab_id) => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                if let Some(target_hwnd) = find_any_other_anvil_window(self.hwnd, self.is_private) {
                    self.merge_tab_to_window(tab_id, target_hwnd, None);
                } else {
                    self.show_toast("Birleştirilecek başka pencere bulunamadı");
                }
            }
            PopupAction::MoveTabWorkspace(tab_id, ws_id) => {
                let now_ms = now_epoch_ms();
                let was_visible = self.session.visible_tab_ids().contains(&tab_id);
                if self.session.move_tab_to_workspace(tab_id, ws_id, now_ms) {
                    self.session_dirty = true;
                    self.sleep.schedule_workspace_grace(
                        [tab_id],
                        now_ms,
                        self.settings.workspace_grace_seconds,
                    );
                    if was_visible {
                        self.webview.set_tab_visible(tab_id, false, true);
                    }
                    self.exit_html_fullscreen_if_tab_hidden();
                    self.sync_layout_and_views();
                    self.ensure_visible_tabs_mounted();
                    self.sync_url_display();
                    self.refresh_password_match_cache();
                    self.refresh_bookmark_star_state();
                    self.sync_status_pill();
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.invalidate();
            }
            PopupAction::SwitchWorkspace(ws_id) => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.switch_workspace_by_id(ws_id);
            }
            PopupAction::SleepWorkspaceInactiveTabs(ws_id) => {
                let visible_ids = self.session.visible_tab_ids();
                let candidates: Vec<TabId> = self
                    .session
                    .workspaces()
                    .iter()
                    .find(|w| w.id == ws_id)
                    .map(|ws| {
                        ws.tabs
                            .iter()
                            .filter(|t| {
                                t.lifecycle == TabLifecycleState::BackgroundLive
                                    && !visible_ids.contains(&t.id)
                                    && !t.pinned
                                    && !t.playing_audio
                                    && !t.active_download
                                    && extract_domain(&t.url).is_none_or(|dom| {
                                        !crate::lifecycle::SleepCoordinator::domain_matches_allowlist(
                                            &dom,
                                            &self.settings.never_sleep_domains,
                                        )
                                    })
                            })
                            .map(|t| t.id)
                            .collect()
                    })
                    .unwrap_or_default();
                let mut slept_count = 0usize;
                for tid in candidates {
                    if self.sleep.sleep_tab_now(&self.session, tid) {
                        let preview = self.preview_path_for(tid);
                        self.webview.prepare_and_sleep_tab(tid, preview, true);
                        slept_count += 1;
                    }
                }
                if slept_count > 0 {
                    self.request_ram_sample();
                    self.show_toast(format!("{slept_count} pasif sekme uyutuldu."));
                } else {
                    self.show_toast("Uyutulacak pasif sekme yok.");
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.invalidate();
            }
            PopupAction::CreateWorkspaceQuick => {
                let now_ms = now_epoch_ms();
                let mut n = self.session.workspaces().len() + 1;
                let default_name = loop {
                    let candidate = format!("Alan {n}");
                    if !self
                        .session
                        .workspaces()
                        .iter()
                        .any(|w| w.name.eq_ignore_ascii_case(&candidate))
                    {
                        break candidate;
                    }
                    n += 1;
                };
                let new_id = self.session.add_workspace(default_name.clone(), now_ms);
                self.session_dirty = true;
                self.sync_layout_and_views();
                self.invalidate();
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
                let anchor = self
                    .layout
                    .workspace_rects
                    .iter()
                    .find(|(id, r)| *id == new_id && !r.is_empty())
                    .map(|(_, r)| *r)
                    .unwrap_or_else(|| {
                        if !self.layout.left_rail.is_empty() {
                            self.layout.left_rail
                        } else {
                            self.layout.top_bar
                        }
                    });
                let kind = PopupKind::WorkspaceContextMenu {
                    workspace_id: new_id,
                    renaming: true,
                    name_draft: default_name,
                };
                let data = self.build_popover_data(None, Vec::new(), false, false);
                let screen_rect = client_rect_to_screen(self.hwnd, anchor);
                self.set_last_popover_kind(Some(kind.clone()));
                self.deferred_ops.push(DeferredWinOp::ShowPopover {
                    kind,
                    screen_rect,
                    data,
                    theme_id: self.settings.theme,
                    dpi_scale: self.dpi_scale,
                });
            }
            PopupAction::BeginRenameWorkspace(ws_id) => {
                let current_name = self
                    .session
                    .workspaces()
                    .iter()
                    .find(|w| w.id == ws_id)
                    .map(|w| w.name.clone())
                    .unwrap_or_default();
                let next_kind = PopupKind::WorkspaceContextMenu {
                    workspace_id: ws_id,
                    renaming: true,
                    name_draft: current_name,
                };
                self.set_last_popover_kind(Some(next_kind.clone()));
                let data = self.build_popover_data(None, Vec::new(), false, false);
                self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                    only_kind: Some(next_kind),
                    data,
                    theme_id: self.settings.theme,
                    dpi_scale: self.dpi_scale,
                });
            }
            PopupAction::WorkspaceRenameInput(text) => {
                if let Some(PopupKind::WorkspaceContextMenu {
                    workspace_id,
                    renaming: true,
                    ref mut name_draft,
                }) = self.last_popover_kind
                {
                    let prev_empty = name_draft.trim().is_empty();
                    *name_draft = text;
                    let now_empty = name_draft.trim().is_empty();
                    if prev_empty != now_empty {
                        let next_kind = PopupKind::WorkspaceContextMenu {
                            workspace_id,
                            renaming: true,
                            name_draft: name_draft.clone(),
                        };
                        let data = self.build_popover_data(None, Vec::new(), false, false);
                        self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                            only_kind: Some(next_kind),
                            data,
                            theme_id: self.settings.theme,
                            dpi_scale: self.dpi_scale,
                        });
                    }
                }
            }
            PopupAction::RenameWorkspace(ws_id, new_name) => {
                let trimmed = new_name.trim().to_string();
                if !trimmed.is_empty() && self.session.rename_workspace(ws_id, trimmed.clone()) {
                    self.session_dirty = true;
                    self.invalidate();
                    self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
                    self.show_toast(format!("Çalışma alanı '{trimmed}' olarak adlandırıldı."));
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::DeleteWorkspaceFromMenu(ws_id) => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                if self.session.workspaces().len() <= 1 {
                    return;
                }
                let ws_info = self
                    .session
                    .workspaces()
                    .iter()
                    .find(|w| w.id == ws_id)
                    .map(|w| (w.name.clone(), w.tabs.len()));
                if let Some((name, tab_count)) = ws_info {
                    if tab_count > 0 {
                        self.deferred_ops.push(DeferredWinOp::ConfirmDeleteWorkspace {
                            workspace_id: ws_id,
                            name,
                            tab_count,
                        });
                    } else {
                        self.delete_workspace_by_id(ws_id);
                    }
                }
            }
            PopupAction::JumpTabHistory(target_idx) => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                let tab_id = self.session.focused_tab_id();
                let old_url = self
                    .session
                    .tab(tab_id)
                    .map(|t| t.url.clone())
                    .unwrap_or_default();
                if let Some(url) = self.session.jump_history(tab_id, target_idx) {
                    self.session_dirty = true;
                    self.pending_nav_dir.remove(&tab_id);
                    self.history_desynced_tabs.insert(tab_id);
                    let _ = self.apply_site_zoom_if_host_changed(tab_id, &old_url, &url);
                    if let Some(tab) = self.session.tab_mut(tab_id) {
                        tab.crashed = false;
                        tab.form_dirty = false;
                        if let Some(route) = canonical_internal_url(&url) {
                            tab.title = Self::internal_page_title(route).to_string();
                        }
                    }
                    if let Some(route) = canonical_internal_url(&url) {
                        self.pending_history_jump.remove(&tab_id);
                        self.loaded_home_tabs.insert(tab_id);
                        self.tab_favicons.remove(&tab_id);
                        if !self.wake_tab_if_sleeping(tab_id) {
                            let html = self.render_internal_page(route, tab_id);
                            self.webview.navigate_to_html(tab_id, &html);
                        }
                    } else {
                        self.loaded_home_tabs.remove(&tab_id);
                        self.load_tab_favicon_from_cache(tab_id, &url);
                        self.pending_history_jump.insert(tab_id, target_idx);
                        if !self.wake_tab_if_sleeping(tab_id) {
                            self.webview.navigate(tab_id, &url);
                        }
                    }
                    self.reset_find_match_count_if_visible();
                    self.sync_url_display();
                    self.refresh_password_match_cache();
                    self.refresh_bookmark_star_state();
                    self.sync_layout_and_views();
                    self.invalidate();
                }
            }
            PopupAction::ToggleSplitView => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.toggle_split_view();
            }
            PopupAction::ToggleSidebar => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.toggle_sidebar();
            }
            PopupAction::ToggleGameFlowMode => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.toggle_game_flow_mode();
            }
            PopupAction::ClearBrowsingData => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.open_clear_browsing_data_section();
            }
            PopupAction::DuplicateTab(tab_id) => {
                let now_ms = now_epoch_ms();
                let old_visible = self.session.visible_tab_ids();
                self.capture_visible_previews(&old_visible);
                if let Some(new_id) = self.session.duplicate_tab(tab_id, now_ms) {
                    self.session_dirty = true;
                    if let Some(url) = self.session.tab(new_id).map(|t| t.url.clone()) {
                        if !crate::config::is_internal_url(&url) {
                            self.load_tab_favicon_from_cache(new_id, &url);
                        }
                    }
                    let new_visible = self.session.visible_tab_ids();
                    for prev_id in old_visible {
                        if !new_visible.contains(&prev_id) {
                            self.webview.set_tab_visible(prev_id, false, true);
                        }
                    }
                    self.sync_layout_and_views();
                    self.ensure_active_tab_scrolled_into_view();
                    self.sync_active_tab_indicator_target(true);
                    self.ensure_visible_tabs_mounted();
                    self.reset_find_match_count_if_visible();
                    self.sync_url_display();
                    self.refresh_password_match_cache();
                    self.refresh_bookmark_star_state();
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.invalidate();
            }
            PopupAction::CloseTab(tab_id) => {
                self.close_tab_by_id_ex(tab_id, true, false);
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::Navigate(url) => {
                let was_url_edit = self.url_edit_active;
                if was_url_edit {
                    self.url_edit_active = false;
                    self.pending_autocomplete_query = None;
                    self.deferred_ops.push(DeferredWinOp::CancelAutocompleteTimer);
                    self.motion
                        .url_focus_alpha
                        .set_target(0.0, ChromeMotionState::URL_FOCUS_DURATION_SECS);
                    self.ensure_anim_timer();
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                if let Some(route) = canonical_internal_url(&url) {
                    self.open_or_focus_internal_page(route);
                } else {
                    let target_url = resolve_omnibox_with_custom(
                        &url,
                        self.settings.search_engine,
                        self.settings.custom_search_url.as_deref(),
                    );
                    let tab_id = self.session.focused_tab_id();
                    self.navigate_tab(tab_id, &target_url);
                }
                if was_url_edit {
                    self.deferred_ops.push(DeferredWinOp::HideUrlEdit {
                        focus_webview: Some(self.session.focused_tab_id()),
                    });
                    self.invalidate_rect(self.layout.top_bar);
                }
                self.show_next_permission_popover();
            }
            PopupAction::SwitchToTab(tab_id) => {
                let was_url_edit = self.url_edit_active;
                if was_url_edit {
                    self.url_edit_active = false;
                    self.pending_autocomplete_query = None;
                    self.deferred_ops.push(DeferredWinOp::CancelAutocompleteTimer);
                    self.motion
                        .url_focus_alpha
                        .set_target(0.0, ChromeMotionState::URL_FOCUS_DURATION_SECS);
                    self.ensure_anim_timer();
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                let owner_ws = self
                    .session
                    .workspaces()
                    .iter()
                    .find(|w| w.tabs.iter().any(|t| t.id == tab_id))
                    .map(|w| w.id);
                if let Some(ws_id) = owner_ws {
                    if ws_id != self.session.active_workspace_id() {
                        self.switch_workspace_by_id(ws_id);
                    }
                }
                self.activate_tab_by_id(tab_id);
                if was_url_edit {
                    self.deferred_ops.push(DeferredWinOp::HideUrlEdit {
                        focus_webview: Some(self.session.focused_tab_id()),
                    });
                    self.invalidate_rect(self.layout.top_bar);
                }
                self.show_next_permission_popover();
            }
            PopupAction::OpenLibrary(lib_tab) => {
                let kind = PopupKind::LibraryDrawer(lib_tab);
                let anchor = if !self.layout.menu_btn.is_empty() {
                    self.layout.menu_btn
                } else {
                    Rect::new(self.client_w - 40, 32, 32, 28)
                };
                let screen_rect = client_rect_to_screen(self.hwnd, anchor);
                let data = self.build_popover_data(None, Vec::new(), true, false);
                self.set_last_popover_kind(Some(kind.clone()));
                self.deferred_ops.push(DeferredWinOp::ShowPopover {
                    kind,
                    screen_rect,
                    data,
                    theme_id: self.settings.theme,
                    dpi_scale: self.dpi_scale,
                });
            }
            PopupAction::OpenSettings => {
                let anchor = if !self.layout.settings_btn.is_empty() {
                    self.layout.settings_btn
                } else {
                    self.layout.menu_btn
                };
                let screen_rect = client_rect_to_screen(self.hwnd, anchor);
                self.last_settings_anchor = screen_rect;
                let kind = PopupKind::SettingsDrawer(SettingsCategory::General);
                let data = self.build_popover_data(None, Vec::new(), false, false);
                self.set_last_popover_kind(Some(kind.clone()));
                self.deferred_ops.push(DeferredWinOp::ShowPopover {
                    kind,
                    screen_rect,
                    data,
                    theme_id: self.settings.theme,
                    dpi_scale: self.dpi_scale,
                });
            }
            PopupAction::SetSettingsCategory(cat) => {
                if cat != SettingsCategory::Passwords {
                    self.confirm_clear_passwords_until = None;
                }
                let screen_rect = self.settings_anchor_screen_rect();
                let kind = PopupKind::SettingsDrawer(cat);
                let data = self.build_popover_data(
                    None,
                    Vec::new(),
                    false,
                    cat == SettingsCategory::Passwords,
                );
                self.set_last_popover_kind(Some(kind.clone()));
                self.deferred_ops.push(DeferredWinOp::ShowPopover {
                    kind,
                    screen_rect,
                    data,
                    theme_id: self.settings.theme,
                    dpi_scale: self.dpi_scale,
                });
            }
            PopupAction::SetHomepage(url) => {
                let trimmed = url.trim();
                if trimmed.eq_ignore_ascii_case(HOME_PAGE_URL)
                    || trimmed.eq_ignore_ascii_case("about:blank")
                    || trimmed.starts_with("http://")
                    || trimmed.starts_with("https://")
                {
                    self.settings.homepage_url = trimmed.to_string();
                    self.save_settings_if_normal();
                }
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "homepage_url": self.settings.homepage_url,
                }));
            }
            PopupAction::SetHomepageToCurrent => {
                let focused = self.session.focused_tab_id();
                if let Some(cur) = self.session.tab(focused).map(|t| t.url.clone()) {
                    if cur == HOME_PAGE_URL
                        || cur.starts_with("http://")
                        || cur.starts_with("https://")
                    {
                        self.settings.homepage_url = cur;
                        self.save_settings_if_normal();
                    }
                }
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "homepage_url": self.settings.homepage_url,
                }));
            }
            PopupAction::SetNewTabBehavior(beh) => {
                self.settings.new_tab_behavior = beh;
                self.save_settings_if_normal();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "new_tab_behavior": beh,
                }));
            }
            PopupAction::SetStartupBehavior(beh) => {
                self.settings.startup_behavior = beh;
                self.save_settings_if_normal();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "startup_behavior": beh,
                }));
            }
            PopupAction::SetDefaultZoomPercent(pct) => {
                let prev_factor = self.settings.default_zoom_factor();
                self.settings.default_zoom_percent = pct.clamp(50, 200);
                self.save_settings_if_normal();
                let factor = self.settings.default_zoom_factor();
                let all_ids: Vec<TabId> = self
                    .session
                    .workspaces()
                    .iter()
                    .flat_map(|w| w.tabs.iter().map(|t| t.id))
                    .collect();
                for tid in all_ids {
                    let matches_prev_default = self
                        .session
                        .tab(tid)
                        .is_some_and(|tab| (tab.zoom_factor - prev_factor).abs() < 0.005);
                    if matches_prev_default {
                        if let Some(tab) = self.session.tab_mut(tid) {
                            tab.zoom_factor = factor;
                        }
                        self.webview.set_zoom(tid, factor);
                    }
                }
                self.session_dirty = true;
                self.sync_layout_and_views();
                self.invalidate();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "default_zoom_percent": self.settings.default_zoom_percent,
                }));
            }
            PopupAction::SetTabBarPosition(pos) => {
                self.cancel_sidebar_hover_timers();
                self.sidebar_hover_open = false;
                self.settings.tab_bar_position = pos;
                self.tab_scroll_offset = 0;
                self.motion.tab_scroll.snap(0.0);
                if pos == TabBarPosition::Top {
                    let target = if self.settings.sidebar_expanded {
                        1.0
                    } else {
                        0.0
                    };
                    self.motion.sidebar_progress.snap(target);
                }
                self.save_settings_if_normal();
                self.sync_layout_and_views();
                self.sync_active_tab_indicator_target(false);
                self.invalidate();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "tab_bar_position": pos,
                }));
            }
            PopupAction::SetSidebarExpanded(expanded) => {
                self.cancel_sidebar_hover_timers();
                self.sidebar_hover_open = false;
                self.settings.sidebar_expanded = expanded;
                self.save_settings_if_normal();
                let target = if expanded { 1.0 } else { 0.0 };
                if self.settings.tab_bar_position == TabBarPosition::Top {
                    self.motion.sidebar_progress.snap(target);
                } else {
                    self.motion
                        .sidebar_progress
                        .set_target(target, ChromeMotionState::SIDEBAR_DURATION_SECS);
                    self.ensure_anim_timer();
                }
                self.sync_layout_and_views();
                self.invalidate();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "sidebar_expanded": expanded,
                }));
            }
            PopupAction::SetAnimationSpeed(speed) => {
                self.set_animation_speed(speed);
            }
            PopupAction::ToggleHoverPreview => {
                self.settings.hover_preview_enabled = !self.settings.hover_preview_enabled;
                if !self.settings.hover_preview_enabled {
                    self.hovered_preview_tab = None;
                    self.pending_hover = None;
                    self.deferred_ops
                        .push(DeferredWinOp::CancelHoverTimerAndHide);
                }
                self.save_settings_if_normal();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "toggles": { "hover_preview_enabled": self.settings.hover_preview_enabled },
                }));
            }
            PopupAction::ToggleShowHomeButton => {
                self.settings.show_home_button = !self.settings.show_home_button;
                self.save_settings_if_normal();
                self.sync_layout_and_views();
                self.invalidate();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "toggles": { "show_home_button": self.settings.show_home_button },
                }));
            }
            PopupAction::ToggleShowBookmarksBar => {
                self.toggle_bookmarks_bar();
            }
            PopupAction::ToggleShowRamPill => {
                self.settings.show_ram_pill = !self.settings.show_ram_pill;
                self.save_settings_if_normal();
                self.sync_layout_and_views();
                self.invalidate();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "toggles": { "show_ram_pill": self.settings.show_ram_pill },
                }));
            }
            PopupAction::ToggleShowWorkspaces => {
                self.settings.show_workspaces = !self.settings.show_workspaces;
                self.save_settings_if_normal();
                self.sync_layout_and_views();
                self.invalidate();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "toggles": { "show_workspaces": self.settings.show_workspaces },
                }));
            }
            PopupAction::SetWorkspaceGraceSeconds(secs) => {
                self.settings.workspace_grace_seconds = secs;
                self.save_settings_if_normal();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "workspace_grace_seconds": secs,
                }));
            }
            PopupAction::SleepBackgroundTabsNow => {
                let due = self
                    .sleep
                    .sleep_all_inactive_now(&self.session, &self.settings);
                for tab_id in due {
                    let preview = self.preview_path_for(tab_id);
                    self.loaded_home_tabs.remove(&tab_id);
                    self.webview.prepare_and_sleep_tab(tab_id, preview, true);
                }
                self.request_ram_sample();
                self.invalidate();
                self.refresh_settings_popover();
            }
            PopupAction::TogglePasswordAutosave => {
                self.settings.password_autosave_enabled =
                    !self.settings.password_autosave_enabled;
                if self.is_private {
                    self.webview.apply_autofill_settings(false, false);
                } else {
                    self.webview.apply_autofill_settings(
                        self.settings.password_autosave_enabled,
                        self.settings.general_autofill_enabled,
                    );
                }
                self.sync_webview_password_capture_script();
                self.save_settings_if_normal();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "toggles": { "password_autosave_enabled": self.settings.password_autosave_enabled },
                }));
            }
            PopupAction::ToggleGeneralAutofill => {
                self.settings.general_autofill_enabled =
                    !self.settings.general_autofill_enabled;
                if self.is_private {
                    self.webview.apply_autofill_settings(false, false);
                } else {
                    self.webview.apply_autofill_settings(
                        self.settings.password_autosave_enabled,
                        self.settings.general_autofill_enabled,
                    );
                }
                self.save_settings_if_normal();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "toggles": { "general_autofill_enabled": self.settings.general_autofill_enabled },
                }));
            }
            PopupAction::ImportChromeAll => {
                self.confirm_clear_passwords_until = None;
                self.start_chrome_all_import_background(Some(
                    crate::chrome_import::ALL_PROFILES_ID.to_string(),
                ));
            }
            PopupAction::ImportPasswordsCsv => {
                self.confirm_clear_passwords_until = None;
                if !self.is_private {
                    self.deferred_ops.push(DeferredWinOp::PickCsvAndImport);
                }
            }
            PopupAction::DeleteSavedPassword(id) => {
                self.confirm_clear_passwords_until = None;
                if !self.is_private {
                    let action = VaultGatedAction::DeletePassword {
                        id,
                        from_settings_page: false,
                    };
                    if self.is_vault_unlocked() {
                        self.execute_vault_gated_action(action);
                    } else {
                        self.deferred_ops.push(DeferredWinOp::VerifyVaultAndRun(action));
                    }
                }
            }
            PopupAction::ClearAllPasswords => {
                if !self.is_private {
                    if self.is_clear_passwords_armed() {
                        self.confirm_clear_passwords_until = None;
                        let action = VaultGatedAction::ClearAllPasswords {
                            from_settings_page: false,
                        };
                        if self.is_vault_unlocked() {
                            self.execute_vault_gated_action(action);
                        } else {
                            self.deferred_ops.push(DeferredWinOp::VerifyVaultAndRun(action));
                        }
                    } else {
                        self.confirm_clear_passwords_until =
                            Some(Instant::now() + Duration::from_secs(5));
                        self.refresh_settings_popover();
                    }
                }
            }
            PopupAction::AutofillPassword(id) => {
                if !self.is_private {
                    let focused = self.session.focused_tab_id();
                    let tab_info = self
                        .session
                        .tab(focused)
                        .map(|t| (t.url.clone(), t.tls_valid));
                    if let Some((current_url, tls_valid)) = tab_info {
                        if tls_valid == Some(false) {
                            self.show_toast(
                                "Güvensiz SSL sertifikası nedeniyle otomatik doldurma engellendi.",
                            );
                        } else if is_insecure_non_loopback_http(&current_url) {
                            self.show_toast(
                                "Güvensiz HTTP sayfada otomatik doldurma engellendi.",
                            );
                        } else if let Some(rec) = self
                            .db
                            .as_ref()
                            .and_then(|db| db.find_passwords_for_url(&current_url).ok())
                            .and_then(|rows| rows.into_iter().find(|r| r.id == id))
                        {
                            if let Ok(mut plain) = passwords::decrypt_password(&rec.password_blob) {
                                let mut js = passwords::build_autofill_js(&rec.username, &plain);
                                self.webview.execute_script(focused, &js);
                                zeroize_string(&mut js);
                                zeroize_string(&mut plain);
                            }
                        }
                    }
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::CopyPassword(id) => {
                if !self.is_private {
                    let action = VaultGatedAction::CopyPassword {
                        tab_id: None,
                        id,
                        from_popover: true,
                    };
                    if self.is_vault_unlocked() {
                        self.execute_vault_gated_action(action);
                    } else {
                        self.deferred_ops.push(DeferredWinOp::VerifyVaultAndRun(action));
                    }
                }
            }
            PopupAction::ConfirmSaveCapturedPassword => {
                let pending = self.pending_password_save.take();
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                if !self.is_private {
                    if let (Some(cand), Some(ref db)) = (pending, &self.db) {
                        let now_ms = now_epoch_ms() as i64;
                        let res = if let Some(existing_id) = cand.existing_id {
                            let existing = db.get_password_by_id(existing_id).ok().flatten();
                            let (site_name, note) =
                                resolve_preserved_password_meta(existing.as_ref(), &cand.host);
                            db.update_password_by_id(
                                existing_id,
                                &site_name,
                                &cand.url,
                                &cand.username,
                                Some(&cand.password),
                                &note,
                                now_ms,
                            )
                            .map(|_| "Şifre güncellendi.")
                        } else {
                            db.upsert_single_password(
                                &cand.host,
                                &cand.url,
                                &cand.username,
                                &cand.password,
                                "",
                                now_ms,
                            )
                            .map(|_| "Şifre kasaya kaydedildi.")
                        };
                        match res {
                            Ok(msg) => {
                                self.refresh_password_match_cache();
                                self.patch_open_passwords_tabs(Some((msg, false)));
                                self.show_toast(msg);
                                self.invalidate();
                            }
                            Err(err) => {
                                self.show_toast(format!("Şifre kaydedilemedi: {err}"));
                            }
                        }
                    }
                }
            }
            PopupAction::NeverSavePasswordForDomain(host) => {
                self.pending_password_save = None;
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                if !self.is_private && self.settings.add_password_never_save_domain(&host) {
                    self.save_settings_if_normal();
                    self.show_toast(format!("{host} için şifre kaydetme kapatıldı."));
                }
            }
            PopupAction::UrlBarCut => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.deferred_ops
                    .push(DeferredWinOp::UrlBarEditOp(UrlBarEditCommand::Cut));
            }
            PopupAction::UrlBarCopy => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.deferred_ops
                    .push(DeferredWinOp::UrlBarEditOp(UrlBarEditCommand::Copy));
            }
            PopupAction::UrlBarCopyClean => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                let raw = read_window_text(self.url_edit);
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    let cleaned = crate::url_input::strip_tracking_params(trimmed);
                    if copy_text_to_clipboard_plain(self.hwnd, &cleaned) {
                        self.show_toast("Temiz bağlantı kopyalandı");
                    }
                }
                self.deferred_ops
                    .push(DeferredWinOp::UrlBarEditOp(UrlBarEditCommand::SelectAll));
            }
            PopupAction::UrlBarPaste => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.deferred_ops
                    .push(DeferredWinOp::UrlBarEditOp(UrlBarEditCommand::Paste));
            }
            PopupAction::UrlBarPasteAndGo => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                if let Some(raw) = read_clipboard_unicode_text(self.hwnd) {
                    let sanitized = super::wnd_proc::sanitize_url_bar_paste(&raw);
                    if !sanitized.is_empty() {
                        self.submit_url_edit_with_text(Some((sanitized, false, false)));
                    }
                }
            }
            PopupAction::UrlBarSelectAll => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.deferred_ops
                    .push(DeferredWinOp::UrlBarEditOp(UrlBarEditCommand::SelectAll));
            }
            PopupAction::RemoveAdblockPausedDomain(domain) => {
                self.settings.adblock_paused_domains.remove(&domain);
                let next_paused = Arc::new(self.settings.adblock_paused_domains.clone());
                if let Ok(mut guard) = self.paused_domains_shared.write() {
                    *guard = next_paused;
                }
                self.webview.sync_adblock_scripts();
                self.save_settings_if_normal();
                self.invalidate();
                self.refresh_settings_popover();
                let paused: Vec<String> = self.settings.adblock_paused_domains.iter().cloned().collect();
                self.patch_open_settings_tabs(serde_json::json!({
                    "adblock_paused_domains": paused,
                }));
            }
            PopupAction::ToggleClearHistoryOnExit => {
                self.settings.clear_history_on_exit = !self.settings.clear_history_on_exit;
                self.save_settings_if_normal();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "toggles": { "clear_history_on_exit": self.settings.clear_history_on_exit },
                }));
            }
            PopupAction::ClearHistoryNow => {
                if !self.is_private {
                    if let Some(ref db) = self.db {
                        match db.clear_history() {
                            Ok(()) => {
                                self.privacy_status =
                                    Some("Tarama geçmişi temizlendi.".to_string());
                            }
                            Err(err) => {
                                self.privacy_status = Some(format!("Hata: {err}"));
                            }
                        }
                    }
                    self.refresh_open_internal_tabs(Some(HISTORY_PAGE_URL));
                }
                self.refresh_settings_popover();
            }
            PopupAction::ClearPreviewCacheNow => {
                if !self.is_private {
                    let mut removed = 0usize;
                    if let Ok(entries) = std::fs::read_dir(self.paths.previews_dir()) {
                        for entry in entries.flatten() {
                            if entry.path().is_file()
                                && std::fs::remove_file(entry.path()).is_ok()
                            {
                                removed += 1;
                            }
                        }
                    }
                    let all_ids: Vec<TabId> = self
                        .session
                        .workspaces()
                        .iter()
                        .flat_map(|w| w.tabs.iter().map(|t| t.id))
                        .collect();
                    for tid in all_ids {
                        if let Some(tab) = self.session.tab_mut(tid) {
                            tab.preview_path = None;
                        }
                    }
                    self.privacy_status =
                        Some(format!("{removed} önizleme dosyası silindi."));
                }
                self.refresh_settings_popover();
            }
            PopupAction::PickDownloadDir => {
                let reopen_drawer = matches!(
                    self.last_popover_kind,
                    Some(PopupKind::SettingsDrawer(_))
                );
                self.deferred_ops
                    .push(DeferredWinOp::PickDownloadDir { reopen_drawer });
            }
            PopupAction::ResetDownloadDir => {
                self.settings.download_dir = None;
                self.webview.set_download_dir(None);
                self.save_settings_if_normal();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "download_dir": "Varsayılan (İndirilenler)",
                }));
            }
            PopupAction::ToggleAutoCheckUpdates => {
                self.settings.auto_check_updates = !self.settings.auto_check_updates;
                self.save_settings_if_normal();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "toggles": { "auto_check_updates": self.settings.auto_check_updates },
                }));
            }
            PopupAction::OpenPrivateWindow => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.spawn_private_window();
            }
            PopupAction::OpenDevTools => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                let focused = self.session.focused_tab_id();
                self.webview.open_devtools(focused);
            }
            PopupAction::TakeScreenshot => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.take_screenshot();
            }
            PopupAction::OpenScreenshot(path) => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.deferred_ops
                    .push(DeferredWinOp::OpenScreenshotFile(path));
            }
            PopupAction::RevealScreenshot(path) => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.deferred_ops
                    .push(DeferredWinOp::RevealScreenshotFile(path));
            }
            PopupAction::CopyScreenshotImage(path) => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.deferred_ops
                    .push(DeferredWinOp::CopyScreenshotImage(path));
            }
            PopupAction::ToggleBookmark => {
                self.open_bookmark_popover_for_focused();
            }
            PopupAction::SetBookmarkGroup { url, group_name } => {
                if !self.is_private {
                    let edited_title = match self.last_popover_kind.as_ref() {
                        Some(PopupKind::BookmarkPopover(bm)) if bm.url == url => {
                            let t = bm.title.trim();
                            (!t.is_empty()).then(|| t.to_string())
                        }
                        _ => None,
                    };
                    let res = self.db.as_ref().map(|db| {
                        if let Some(ref title) = edited_title {
                            db.update_bookmark(&url, &url, title, &group_name)
                        } else {
                            db.update_bookmark_group(&url, &group_name)
                        }
                    });
                    match res {
                        Some(Ok(true)) => {
                            self.reload_bookmark_bar_entries();
                            self.refresh_open_home_tabs();
                            self.invalidate();
                            self.show_toast(format!("Yer imi '{group_name}' klasörüne taşındı."));
                        }
                        Some(Ok(false)) => {
                            self.show_toast("Taşınacak yer imi bulunamadı.".to_string());
                        }
                        Some(Err(err)) => {
                            self.show_toast(format!("Yer imi taşınamadı: {err}"));
                        }
                        None => {
                            self.show_toast("Veritabanı kullanılamıyor.".to_string());
                        }
                    }
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::BookmarkEditInput(text) => {
                if let Some(PopupKind::BookmarkPopover(ref mut bm)) = self.last_popover_kind {
                    if bm.creating_folder {
                        let prev_empty = bm.new_folder_name.trim().is_empty();
                        bm.new_folder_name = text;
                        let now_empty = bm.new_folder_name.trim().is_empty();
                        if prev_empty != now_empty {
                            let next_kind = PopupKind::BookmarkPopover(bm.clone());
                            let data = self.build_popover_data(None, Vec::new(), false, false);
                            self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                                only_kind: Some(next_kind),
                                data,
                                theme_id: self.settings.theme,
                                dpi_scale: self.dpi_scale,
                            });
                        }
                    } else {
                        bm.title = text;
                    }
                }
            }
            PopupAction::BookmarkToggleNewFolder(creating) => {
                if let Some(PopupKind::BookmarkPopover(ref mut bm)) = self.last_popover_kind {
                    bm.creating_folder = creating;
                    bm.new_folder_name.clear();
                    let next_kind = PopupKind::BookmarkPopover(bm.clone());
                    let data = self.build_popover_data(None, Vec::new(), false, false);
                    self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                        only_kind: Some(next_kind),
                        data,
                        theme_id: self.settings.theme,
                        dpi_scale: self.dpi_scale,
                    });
                }
            }
            PopupAction::BookmarkCreateFolder(raw_name) => {
                let folder_name = raw_name.trim().to_string();
                if let Some(PopupKind::BookmarkPopover(ref mut bm)) = self.last_popover_kind {
                    if !folder_name.is_empty() {
                        if !bm.groups.iter().any(|g| g == &folder_name) {
                            bm.groups.push(folder_name.clone());
                        }
                        bm.current_group = folder_name.clone();
                        let bm_url = bm.url.clone();
                        let bm_title = if bm.title.trim().is_empty() {
                            extract_domain(&bm_url).unwrap_or_else(|| bm_url.clone())
                        } else {
                            bm.title.trim().to_string()
                        };
                        bm.title = bm_title.clone();
                        bm.creating_folder = false;
                        bm.new_folder_name.clear();
                        let next_kind = PopupKind::BookmarkPopover(bm.clone());
                        if !self.is_private {
                            if let Some(ref db) = self.db {
                                let _ = db.update_bookmark(
                                    &bm_url,
                                    &bm_url,
                                    &bm_title,
                                    &folder_name,
                                );
                            }
                            self.reload_bookmark_bar_entries();
                            self.refresh_open_home_tabs();
                            self.invalidate();
                            self.show_toast(format!("'{folder_name}' klasörü oluşturuldu."));
                        }
                        let data = self.build_popover_data(None, Vec::new(), false, false);
                        self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                            only_kind: Some(next_kind),
                            data,
                            theme_id: self.settings.theme,
                            dpi_scale: self.dpi_scale,
                        });
                    }
                }
            }
            PopupAction::UpdateBookmarkMeta {
                url,
                title,
                group_name,
            } => {
                if !self.is_private {
                    let effective_title = if title.trim().is_empty() {
                        extract_domain(&url).unwrap_or_else(|| url.clone())
                    } else {
                        title.trim().to_string()
                    };
                    let res = self
                        .db
                        .as_ref()
                        .map(|db| db.update_bookmark(&url, &url, &effective_title, &group_name));
                    match res {
                        Some(Ok(true)) => {
                            self.reload_bookmark_bar_entries();
                            self.refresh_bookmark_star_state();
                            self.refresh_open_home_tabs();
                            self.invalidate();
                            self.show_toast("Yer imi kaydedildi.");
                        }
                        Some(Ok(false)) => {
                            self.show_toast("Güncellenecek yer imi bulunamadı.");
                        }
                        Some(Err(err)) => {
                            self.show_toast(format!("Yer imi kaydedilemedi: {err}"));
                        }
                        None => {
                            self.show_toast("Veritabanı kullanılamıyor.");
                        }
                    }
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::OpenBookmarkInNewTab(url) => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                if let Some(valid) = crate::home_page::validate_http_url(&url) {
                    self.open_new_tab(valid);
                }
            }
            PopupAction::OpenBookmarkInSplit(url) => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                if let Some(valid) = crate::home_page::validate_http_url(&url) {
                    self.open_url_in_split(valid);
                }
            }
            PopupAction::OpenBookmarksInNewTabs(urls) => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                for url in urls.into_iter().take(15) {
                    if let Some(valid) = crate::home_page::validate_http_url(&url) {
                        self.open_new_tab(valid);
                    }
                }
            }
            PopupAction::CopyText(text) => {
                let from_auto = matches!(self.last_popover_kind, Some(PopupKind::Autocomplete));
                let _ = copy_text_to_clipboard_plain(self.hwnd, &text);
                if from_auto {
                    self.show_toast("Sonuç kopyalandı");
                    self.cancel_url_edit(true);
                } else {
                    self.show_toast("Adres panoya kopyalandı.");
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::EditBookmark(bm) => {
                let anchor = if !self.layout.bookmarks_bar.is_empty() {
                    self.layout
                        .bookmark_bar_items
                        .iter()
                        .find(|&&(idx, _)| {
                            matches!(
                                self.bookmark_bar_entries.get(idx),
                                Some(BookmarkBarSlot::Item(b)) if b.url == bm.url
                            )
                        })
                        .map(|&(_, r)| r)
                        .unwrap_or(self.layout.bookmarks_bar)
                } else {
                    self.layout.url_box
                };
                self.open_bookmark_popover_for_existing(bm, anchor);
            }
            PopupAction::RemoveBookmarkByUrl(url) => {
                if !self.is_private {
                    if let Some(ref db) = self.db {
                        let _ = db.remove_bookmark(&url);
                    }
                    self.reload_bookmark_bar_entries();
                    self.refresh_open_home_tabs();
                    self.invalidate();
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::OpenHomeFromBookmark => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.open_or_focus_internal_page(HOME_PAGE_URL);
            }
            PopupAction::RemoveBookmark(url) => {
                if !self.is_private {
                    if let Some(ref db) = self.db {
                        let _ = db.remove_bookmark(&url);
                    }
                    self.reload_bookmark_bar_entries();
                    self.refresh_open_home_tabs();
                    self.invalidate();
                }
                let data = self.build_popover_data(None, Vec::new(), true, false);
                self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                    only_kind: Some(PopupKind::LibraryDrawer(LibraryTab::Bookmarks)),
                    data,
                    theme_id: self.settings.theme,
                    dpi_scale: self.dpi_scale,
                });
            }
            PopupAction::OpenDownload(id) => {
                self.open_download_entry(id);
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::DownloadPause { download_id, db_id } => {
                let target_id = download_id.or_else(|| {
                    db_id.and_then(|id| {
                        self.download_rows
                            .iter()
                            .find(|(_, t)| t.db_row_id == Some(id))
                            .map(|(&dl_id, _)| dl_id)
                    })
                });
                if let Some(dl_id) = target_id {
                    let _ = self.webview.pause_download(dl_id);
                }
            }
            PopupAction::DownloadResume { download_id, db_id } => {
                let target_id = download_id.or_else(|| {
                    db_id.and_then(|id| {
                        self.download_rows
                            .iter()
                            .find(|(_, t)| t.db_row_id == Some(id))
                            .map(|(&dl_id, _)| dl_id)
                    })
                });
                if let Some(dl_id) = target_id {
                    let _ = self.webview.resume_download(dl_id);
                }
            }
            PopupAction::DownloadCancel { download_id, db_id } => {
                let target_id = download_id.or_else(|| {
                    db_id.and_then(|id| {
                        self.download_rows
                            .iter()
                            .find(|(_, t)| t.db_row_id == Some(id))
                            .map(|(&dl_id, _)| dl_id)
                    })
                });
                if let Some(dl_id) = target_id {
                    let _ = self.webview.cancel_download(dl_id);
                }
            }
            PopupAction::DownloadOpen { db_id, dest_path } => {
                if let Some(id) = db_id.filter(|_| !self.is_private) {
                    self.open_download_entry(id);
                } else if !dest_path.is_empty() && std::path::Path::new(&dest_path).exists() {
                    let warn_dangerous =
                        super::internal_bridge::is_dangerous_download_ext(&dest_path);
                    self.deferred_ops.push(DeferredWinOp::OpenDownloadConfirmed {
                        path: dest_path,
                        warn_dangerous,
                    });
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::DownloadReveal { db_id, dest_path } => {
                let resolved = if !dest_path.is_empty() {
                    Some(dest_path)
                } else if !self.is_private {
                    db_id.and_then(|id| {
                        self.db
                            .as_ref()
                            .and_then(|db| db.list_downloads(500).ok())
                            .and_then(|list| list.into_iter().find(|d| d.id == id))
                            .map(|d| d.dest_path)
                    })
                } else {
                    None
                };
                if let Some(path) = resolved {
                    if std::path::Path::new(&path).exists() {
                        let _ = shell_reveal_in_explorer(&path);
                    }
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            PopupAction::OpenAllDownloads => {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                self.open_or_focus_internal_page(DOWNLOADS_PAGE_URL);
            }
            PopupAction::ResolvePermission {
                request_id,
                allow,
                remember,
            } => {
                let persist = remember && !self.is_private;
                let decision = match (allow, persist) {
                    (true, true) => PermissionDecision::AllowAlways,
                    (true, false) => PermissionDecision::AllowOnce,
                    (false, true) => PermissionDecision::DenyAlways,
                    (false, false) => PermissionDecision::DenyOnce,
                };
                let perm_meta = self
                    .active_permission_request
                    .as_ref()
                    .filter(|r| r.request_id == request_id)
                    .cloned();
                let _ = self.webview.resolve_permission(request_id, decision);
                if persist {
                    if let Some(meta) = perm_meta.as_ref() {
                        self.settings
                            .site_permissions
                            .entry(meta.origin.clone())
                            .or_default()
                            .insert(meta.permission.clone(), allow);
                        self.save_settings_if_normal();
                        let perm_patch = self.build_site_permissions_patch_json();
                        self.patch_open_settings_tabs(perm_patch);
                    }
                }
                if perm_meta.is_some() {
                    self.active_permission_request = None;
                }
                if matches!(
                    self.last_popover_kind,
                    Some(PopupKind::PermissionPopover(ref p)) if p.request_id == request_id
                ) {
                    self.set_last_popover_kind(None);
                    self.deferred_ops.push(DeferredWinOp::HidePopover);
                }
                self.show_next_permission_popover();
            }
            PopupAction::PermissionDismissed(request_id) => {
                let _ = self
                    .webview
                    .resolve_permission(request_id, PermissionDecision::Dismiss);
                let was_active = self
                    .active_permission_request
                    .as_ref()
                    .is_some_and(|r| r.request_id == request_id);
                if was_active {
                    self.active_permission_request = None;
                }
                if matches!(
                    self.last_popover_kind,
                    Some(PopupKind::PermissionPopover(ref p)) if p.request_id == request_id
                ) {
                    self.set_last_popover_kind(None);
                }
                if self.last_popover_kind.is_none()
                    && !self.popup_open_flag.get()
                    && !self.url_edit_active
                {
                    self.show_next_permission_popover();
                }
            }
            PopupAction::PopupHidden => {
                if !self.popup_open_flag.get() {
                    let was_url_ctx =
                        matches!(self.last_popover_kind, Some(PopupKind::UrlBarContextMenu(_)));
                    self.set_last_popover_kind(None);
                    if was_url_ctx && self.url_edit_active {
                        self.cancel_url_edit(false);
                    }
                    self.maybe_arm_sidebar_hover_collapse_from_cursor();
                    if !self.url_edit_active && self.active_permission_request.is_none() {
                        self.show_next_permission_popover();
                    }
                }
            }
            PopupAction::FindQuery {
                query,
                forward,
                is_incremental,
            } => {
                let focused = self.session.focused_tab_id();
                let cs = with_ctx(self.hwnd, |ctx| ctx.popup_host.find_case_sensitive())
                    .unwrap_or(false);
                self.run_find_in_tab(focused, &query, forward, cs, is_incremental);
            }
            PopupAction::FindToggleCase => {
                let focused = self.session.focused_tab_id();
                let (query, cs) =
                    with_ctx(self.hwnd, |ctx| ctx.popup_host.toggle_find_case_sensitive())
                        .unwrap_or_default();
                if !query.is_empty() {
                    self.run_find_in_tab(focused, &query, true, cs, true);
                }
            }
            PopupAction::CloseFindBar => self.close_find_bar(),
            PopupAction::SetAutoSleepMinutes(mins) => {
                self.settings.auto_sleep_minutes = mins;
                self.save_settings_if_normal();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "auto_sleep_minutes": mins,
                }));
            }
            PopupAction::SetSearchEngine(engine) => {
                self.settings.search_engine = engine;
                self.settings.custom_search_url = None;
                self.sync_webview_search_engine_label();
                self.save_settings_if_normal();
                self.refresh_open_home_tabs();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "search_engine": engine,
                    "custom_search_url": "",
                }));
            }
            PopupAction::AddNeverSleepDomain(domain) => {
                if !self.is_private && !domain.is_empty() {
                    self.settings.never_sleep_domains.insert(domain);
                    self.save_settings_if_normal();
                }
                if matches!(self.last_popover_kind, Some(PopupKind::RamMenu)) {
                    let data = self.build_popover_data(None, Vec::new(), false, false);
                    self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                        only_kind: Some(PopupKind::RamMenu),
                        data,
                        theme_id: self.settings.theme,
                        dpi_scale: self.dpi_scale,
                    });
                } else {
                    self.refresh_settings_popover();
                }
                let domains: Vec<String> = self.settings.never_sleep_domains.iter().cloned().collect();
                self.patch_open_settings_tabs(serde_json::json!({
                    "never_sleep_domains": domains,
                }));
            }
            PopupAction::RemoveNeverSleepDomain(domain) => {
                if !self.is_private {
                    self.settings.never_sleep_domains.remove(&domain);
                    self.save_settings_if_normal();
                }
                self.refresh_settings_popover();
                let domains: Vec<String> = self.settings.never_sleep_domains.iter().cloned().collect();
                self.patch_open_settings_tabs(serde_json::json!({
                    "never_sleep_domains": domains,
                }));
            }
            PopupAction::Dismiss => {
                let was_url_ctx =
                    matches!(self.last_popover_kind, Some(PopupKind::UrlBarContextMenu(_)));
                self.pending_password_save = None;
                if let Some(active) = self.active_permission_request.take() {
                    let _ = self
                        .webview
                        .resolve_permission(active.request_id, PermissionDecision::Dismiss);
                }
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
                if was_url_ctx && self.url_edit_active {
                    self.deferred_ops.push(DeferredWinOp::FocusUrlEdit);
                }
                self.maybe_arm_sidebar_hover_collapse_from_cursor();
                if !self.url_edit_active {
                    self.show_next_permission_popover();
                }
            }
        }
    }

    pub(super) fn open_autocomplete_action_in_new_tab(&mut self, action: PopupAction) {
        let was_url_edit = self.url_edit_active;
        if was_url_edit {
            self.url_edit_active = false;
            self.pending_autocomplete_query = None;
            self.deferred_ops.push(DeferredWinOp::CancelAutocompleteTimer);
            self.motion
                .url_focus_alpha
                .set_target(0.0, ChromeMotionState::URL_FOCUS_DURATION_SECS);
            self.ensure_anim_timer();
        }
        self.set_last_popover_kind(None);
        self.deferred_ops.push(DeferredWinOp::HidePopover);
        let target_url = match action {
            PopupAction::Navigate(url) => Some(
                canonical_internal_url(&url)
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        resolve_omnibox_with_custom(
                            &url,
                            self.settings.search_engine,
                            self.settings.custom_search_url.as_deref(),
                        )
                    }),
            ),
            PopupAction::SwitchToTab(tid) => self.session.tab(tid).map(|t| t.url.clone()),
            other => {
                self.handle_popup_action(other);
                None
            }
        };
        if let Some(url) = target_url {
            self.open_new_tab(url);
        }
        if was_url_edit {
            self.deferred_ops.push(DeferredWinOp::HideUrlEdit {
                focus_webview: Some(self.session.focused_tab_id()),
            });
            self.invalidate_rect(self.layout.top_bar);
        }
        self.show_next_permission_popover();
    }

    pub(crate) fn set_theme(&mut self, theme_id: ThemeId) {
        self.settings.theme = theme_id;
        let theme = theme_by_id(theme_id);
        let bg = opaque_theme_bg(theme);
        self.webview.set_default_background_color(bg.r, bg.g, bg.b);
        self.webview.set_preferred_color_scheme(theme.is_dark);
        self.edit_style
            .apply(self.url_edit, theme, self.dpi_scale);
        self.apply_dwm_attributes();
        let corner_r = self.viewport_corner_radius_px();
        self.webview.set_viewport_corner_radius(corner_r);
        self.save_settings_if_normal();
        let reader_ids: Vec<TabId> = self.reader_mode_tabs.iter().copied().collect();
        for tid in reader_ids {
            let _ = self.apply_reader_mode_to_tab(tid);
        }
        self.refresh_open_internal_tabs(None);
        self.sync_status_pill();
        self.invalidate();
    }

    pub(crate) fn on_tab_hover_changed(&mut self, tab_id: Option<TabId>, tab_rect: Option<Rect>) {
        if self.is_fullscreen()
            || self.popup_open_flag.get()
            || !self.settings.hover_preview_enabled
            || self.settings.game_flow_mode
        {
            if matches!(self.pending_hover, Some(PendingHover::TabPreview(..))) {
                self.pending_hover = None;
                self.deferred_ops
                    .push(DeferredWinOp::CancelHoverTimerAndHide);
            }
            return;
        }
        match (tab_id, tab_rect) {
            (Some(tid), Some(rect)) => {
                self.pending_hover = Some(PendingHover::TabPreview(tid, rect));
                if self.hover_visible_flag.get() {
                    self.show_pending_hover_preview();
                } else {
                    self.deferred_ops.push(DeferredWinOp::ArmHoverTimer);
                }
            }
            _ => {
                if matches!(self.pending_hover, Some(PendingHover::TabPreview(..))) {
                    self.pending_hover = None;
                    self.deferred_ops
                        .push(DeferredWinOp::CancelHoverTimerAndHide);
                }
            }
        }
    }

    pub(super) fn on_tooltip_hover_changed(&mut self, target: HitTarget) {
        if self.is_fullscreen() || self.popup_open_flag.get() {
            self.pending_hover = None;
            self.deferred_ops
                .push(DeferredWinOp::CancelHoverTimerAndHide);
            return;
        }
        let tip: Option<(Rect, String)> = match target {
            HitTarget::SidebarToggle if !self.layout.sidebar_toggle_btn.is_empty() => {
                let lbl = if self.settings.sidebar_expanded {
                    "Kenar Çubuğunu Daralt (Alt+S)"
                } else {
                    "Kenar Çubuğunu Genişlet (Alt+S)"
                };
                Some((self.layout.sidebar_toggle_btn, lbl.to_string()))
            }
            HitTarget::Back if !self.layout.back_btn.is_empty() => {
                Some((self.layout.back_btn, "Geri (Alt+Sol)".to_string()))
            }
            HitTarget::Forward if !self.layout.forward_btn.is_empty() => {
                Some((self.layout.forward_btn, "İleri (Alt+Sağ)".to_string()))
            }
            HitTarget::Reload if !self.layout.reload_btn.is_empty() => {
                let focused = self.session.focused_tab_id();
                let is_loading = self.session.tab(focused).is_some_and(|t| t.is_loading);
                let lbl = if is_loading {
                    "Durdur (Esc)"
                } else {
                    "Yenile (Ctrl+R)"
                };
                Some((self.layout.reload_btn, lbl.to_string()))
            }
            HitTarget::Workspace(ws_id) => self
                .session
                .workspaces()
                .iter()
                .find(|w| w.id == ws_id)
                .zip(
                    self.layout
                        .workspace_rects
                        .iter()
                        .find(|(id, _)| *id == ws_id)
                        .map(|(_, r)| *r),
                )
                .map(|(ws, r)| {
                    (
                        r,
                        format!("Çalışma Alanı: {} ({} sekme)", ws.name, ws.tabs.len()),
                    )
                }),
            HitTarget::Home if !self.layout.home_btn.is_empty() => {
                Some((self.layout.home_btn, "Anasayfa (Alt+Home)".to_string()))
            }
            HitTarget::UrlSecurity if !self.layout.url_security_btn.is_empty() => {
                Some((
                    self.layout.url_security_btn,
                    "Site bilgisi ve izinler".to_string(),
                ))
            }
            HitTarget::UrlReader if !self.layout.url_reader_btn.is_empty() => {
                let focused = self.session.focused_tab_id();
                let lbl = if self.reader_mode_tabs.contains(&focused) {
                    "Okuyucu Modundan Çık (Alt+R)"
                } else {
                    "Okuyucu Modu (Alt+R)"
                };
                Some((self.layout.url_reader_btn, lbl.to_string()))
            }
            HitTarget::UrlBookmark if !self.layout.url_bookmark_btn.is_empty() => {
                let lbl = if self.cached_focused_bookmarked {
                    "Yer imini düzenle (Ctrl+D)"
                } else {
                    "Yer imlerine ekle (Ctrl+D)"
                };
                Some((self.layout.url_bookmark_btn, lbl.to_string()))
            }
            HitTarget::Shield if !self.layout.shield_btn.is_empty() => {
                let focused = self.session.focused_tab_id();
                let paused = self.session.tab(focused).is_some_and(|t| {
                    AdblockService::is_page_paused(&t.url, &self.settings.adblock_paused_domains)
                });
                let lbl = if !self.settings.adblock_enabled {
                    "Kalkan Kapalı"
                } else if paused {
                    "Kalkan Bu Sitede Duraklatıldı"
                } else {
                    "Kalkan & Reklam Engelleyici"
                };
                Some((self.layout.shield_btn, lbl.to_string()))
            }
            HitTarget::ZoomPill if !self.layout.zoom_btn.is_empty() => {
                let focused = self.session.focused_tab_id();
                let pct = self
                    .session
                    .tab(focused)
                    .map(|t| (t.zoom_factor * 100.0).round() as u16)
                    .unwrap_or(self.settings.default_zoom_percent);
                Some((
                    self.layout.zoom_btn,
                    format!("Yakınlaştırma %{pct} · Tıkla: Ayarla · Orta Tık: Sıfırla"),
                ))
            }
            HitTarget::Downloads if !self.layout.downloads_btn.is_empty() => {
                let active_dl = self.download_rows.values().filter(|d| d.in_progress).count();
                let lbl = if active_dl > 0 {
                    format!("İndirmeler · {active_dl} aktif (Ctrl+J)")
                } else {
                    "İndirmeler (Ctrl+J)".to_string()
                };
                Some((self.layout.downloads_btn, lbl))
            }
            HitTarget::MediaHub if !self.layout.media_hub_btn.is_empty() => {
                Some((self.layout.media_hub_btn, "Medya Merkezi".to_string()))
            }
            HitTarget::TabGroupHeader(gid) => self
                .session
                .group_by_id(gid)
                .zip(
                    self.layout
                        .tab_group_rects
                        .iter()
                        .find(|&&(id, _)| id == gid)
                        .map(|&(_, r)| r),
                )
                .map(|(grp, r)| {
                    let count = self.session.tabs_in_group(gid).len();
                    (
                        r,
                        format!(
                            "Sekme Grubu: {} ({count} sekme) · Tıkla: Daralt/Aç · Sağ Tık: Düzenle",
                            grp.name
                        ),
                    )
                }),
            HitTarget::GameMode if !self.layout.game_mode_btn.is_empty() => {
                let lbl = if self.settings.game_flow_mode {
                    "Oyun / Akış Modu Açık (Ctrl+Alt+G)"
                } else {
                    "Oyun / Akış Modu (Ctrl+Alt+G)"
                };
                Some((self.layout.game_mode_btn, lbl.to_string()))
            }
            HitTarget::SplitToggle if !self.layout.split_btn.is_empty() => Some((
                self.layout.split_btn,
                "Bölünmüş Görünüm (Ctrl+Shift+S)".to_string(),
            )),
            HitTarget::RamPill if !self.layout.ram_btn.is_empty() => Some((
                self.layout.ram_btn,
                format!("Bellek Yönetimi · {} MB", self.ram_mb),
            )),
            HitTarget::Menu if !self.layout.menu_btn.is_empty() => {
                Some((self.layout.menu_btn, "Menü".to_string()))
            }
            HitTarget::NewTab if !self.layout.new_tab_btn.is_empty() => {
                Some((self.layout.new_tab_btn, "Yeni Sekme (Ctrl+T)".to_string()))
            }
            HitTarget::TabMute(tid) => self
                .layout
                .tab_mute_rects
                .iter()
                .find(|&&(id, _)| id == tid)
                .map(|&(_, r)| {
                    let muted = self.session.tab(tid).is_some_and(|t| t.muted);
                    let lbl = if muted {
                        "Sesi Aç (Alt+M)"
                    } else {
                        "Sustur (Alt+M)"
                    };
                    (r, lbl.to_string())
                }),
            HitTarget::SplitSwap if !self.layout.split_swap_btn.is_empty() => {
                Some((self.layout.split_swap_btn, "Panelleri Değiştir".to_string()))
            }
            HitTarget::SplitCloseLeft if !self.layout.split_left_close.is_empty() => {
                Some((self.layout.split_left_close, "Sol Paneli Kapat".to_string()))
            }
            HitTarget::SplitCloseRight if !self.layout.split_right_close.is_empty() => {
                Some((self.layout.split_right_close, "Sağ Paneli Kapat".to_string()))
            }
            HitTarget::Passwords if !self.layout.passwords_btn.is_empty() => {
                let lbl = if self.cached_password_match_count > 0 {
                    format!("Kayıtlı Şifreler ({})", self.cached_password_match_count)
                } else {
                    "Şifre Yöneticisi".to_string()
                };
                Some((self.layout.passwords_btn, lbl))
            }
            HitTarget::Settings if !self.layout.settings_btn.is_empty() => {
                Some((self.layout.settings_btn, "Ayarlar (Ctrl+,)".to_string()))
            }
            HitTarget::BookmarkBarItem(idx) => self
                .layout
                .bookmark_bar_items
                .iter()
                .find(|&&(i, _)| i == idx)
                .zip(self.bookmark_bar_entries.get(idx))
                .map(|(&(_, r), slot)| match slot {
                    BookmarkBarSlot::Item(bm) => {
                        let title = if !bm.title.trim().is_empty() {
                            bm.title.trim()
                        } else {
                            bm.url.trim()
                        };
                        (r, format!("{title}\n{}", bm.url))
                    }
                    BookmarkBarSlot::Folder { group_name, items } => {
                        (r, format!("{group_name} ({} yer imi)", items.len()))
                    }
                }),
            HitTarget::BookmarkBarOverflow if !self.layout.bookmarks_bar_overflow.is_empty() => {
                Some((
                    self.layout.bookmarks_bar_overflow,
                    "Diğer Yer İmleri".to_string(),
                ))
            }
            _ => None,
        };
        if let Some((rect, text)) = tip {
            self.pending_hover = Some(PendingHover::Tooltip(rect, text));
            self.deferred_ops.push(DeferredWinOp::ArmHoverTimer);
        } else if matches!(self.pending_hover, Some(PendingHover::Tooltip(..))) {
            self.pending_hover = None;
            self.deferred_ops
                .push(DeferredWinOp::CancelHoverTimerAndHide);
        }
    }

    pub(crate) fn on_bookmark_star_clicked(&mut self, anchor: Rect) {
        self.open_bookmark_popover_with_anchor(anchor);
    }

    pub(crate) fn open_bookmark_popover_for_focused(&mut self) {
        let anchor = if !self.layout.url_bookmark_btn.is_empty() {
            self.layout.url_bookmark_btn
        } else {
            self.layout.url_box
        };
        self.open_bookmark_popover_with_anchor(anchor);
    }

    pub(super) fn open_bookmark_popover_with_anchor(&mut self, anchor: Rect) {
        if self.is_private || anchor.is_empty() {
            return;
        }
        let focused = self.session.focused_tab_id();
        let Some((url, title)) = self
            .session
            .tab(focused)
            .map(|t| (t.url.clone(), t.title.clone()))
        else {
            return;
        };
        if !Self::is_bookmarkable_url(&url) {
            return;
        }
        if self.db.is_none() {
            return;
        }
        let (just_added, effective_title, current_group, mut groups) = {
            let db = self.db.as_ref().expect("checked is_some above");
            let (added, saved_title, grp) = match db.get_bookmark_by_url(&url).ok().flatten() {
                Some(existing) => {
                    let kept_title = if !existing.title.trim().is_empty() {
                        existing.title
                    } else {
                        title.clone()
                    };
                    (false, kept_title, existing.group_name)
                }
                None => {
                    let _ = db.add_bookmark_in_group(
                        &url,
                        &title,
                        DEFAULT_BOOKMARK_GROUP,
                        now_epoch_ms() as i64,
                    );
                    (true, title.clone(), DEFAULT_BOOKMARK_GROUP.to_string())
                }
            };
            let grps = db
                .list_bookmark_groups()
                .unwrap_or_else(|_| vec![DEFAULT_BOOKMARK_GROUP.to_string()]);
            (added, saved_title, grp, grps)
        };
        if just_added {
            self.reload_bookmark_bar_entries();
            self.refresh_open_home_tabs();
            self.invalidate();
        }
        if !groups.iter().any(|g| g == DEFAULT_BOOKMARK_GROUP) {
            groups.insert(0, DEFAULT_BOOKMARK_GROUP.to_string());
        }
        if !groups.iter().any(|g| g == &current_group) {
            groups.push(current_group.clone());
        }
        let model = BookmarkPopoverModel {
            domain: extract_domain(&url).unwrap_or_default(),
            url,
            title: effective_title,
            current_group,
            groups,
            just_added,
            creating_folder: false,
            new_folder_name: String::new(),
        };
        let kind = PopupKind::BookmarkPopover(model);
        let data = self.build_popover_data(None, Vec::new(), false, false);
        let screen_rect = client_rect_to_screen(self.hwnd, anchor);
        self.set_last_popover_kind(Some(kind.clone()));
        self.deferred_ops.push(DeferredWinOp::TogglePopover {
            kind,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(super) fn open_bookmark_popover_for_existing(
        &mut self,
        bm: crate::storage::Bookmark,
        anchor: Rect,
    ) {
        if self.is_private || anchor.is_empty() {
            return;
        }
        let mut groups = self
            .db
            .as_ref()
            .and_then(|db| db.list_bookmark_groups().ok())
            .unwrap_or_else(|| vec![DEFAULT_BOOKMARK_GROUP.to_string()]);
        let current_group = if bm.group_name.trim().is_empty() {
            DEFAULT_BOOKMARK_GROUP.to_string()
        } else {
            bm.group_name.clone()
        };
        if !groups.iter().any(|g| g == DEFAULT_BOOKMARK_GROUP) {
            groups.insert(0, DEFAULT_BOOKMARK_GROUP.to_string());
        }
        if !groups.iter().any(|g| g == &current_group) {
            groups.push(current_group.clone());
        }
        let model = BookmarkPopoverModel {
            domain: extract_domain(&bm.url).unwrap_or_default(),
            url: bm.url,
            title: bm.title,
            current_group,
            groups,
            just_added: false,
            creating_folder: false,
            new_folder_name: String::new(),
        };
        let kind = PopupKind::BookmarkPopover(model);
        let data = self.build_popover_data(None, Vec::new(), false, false);
        let screen_rect = client_rect_to_screen(self.hwnd, anchor);
        self.set_last_popover_kind(Some(kind.clone()));
        self.deferred_ops.push(DeferredWinOp::ShowPopover {
            kind,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(crate) fn open_bookmark_folder_popover(
        &mut self,
        title: String,
        items: Vec<crate::storage::Bookmark>,
        anchor: Rect,
    ) {
        if anchor.is_empty() {
            return;
        }
        let kind = PopupKind::BookmarkFolderPopover { title, items };
        let data = self.build_popover_data(None, Vec::new(), false, false);
        let screen_rect = client_rect_to_screen(self.hwnd, anchor);
        self.set_last_popover_kind(Some(kind.clone()));
        self.deferred_ops.push(DeferredWinOp::TogglePopover {
            kind,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(crate) fn open_bookmark_context_menu(
        &mut self,
        bm: crate::storage::Bookmark,
        client_x: i32,
        client_y: i32,
    ) {
        self.pending_hover = None;
        self.deferred_ops
            .push(DeferredWinOp::CancelHoverTimerAndHide);
        let anchor = client_rect_to_screen(self.hwnd, Rect::new(client_x, client_y, 1, 1));
        let kind = PopupKind::BookmarkContextMenu(bm);
        let data = self.build_popover_data(None, Vec::new(), false, false);
        self.set_last_popover_kind(Some(kind.clone()));
        self.deferred_ops.push(DeferredWinOp::ShowPopover {
            kind,
            screen_rect: anchor,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(crate) fn on_url_security_clicked(&mut self, anchor: Rect) {
        if anchor.is_empty() {
            return;
        }
        let data = self.build_popover_data(None, Vec::new(), false, false);
        let screen_rect = client_rect_to_screen(self.hwnd, anchor);
        self.set_last_popover_kind(Some(PopupKind::SiteInfoPopover));
        self.deferred_ops.push(DeferredWinOp::TogglePopover {
            kind: PopupKind::SiteInfoPopover,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(crate) fn on_zoom_pill_clicked(&mut self, anchor: Rect) {
        if anchor.is_empty() {
            return;
        }
        let data = self.build_popover_data(None, Vec::new(), false, false);
        let screen_rect = client_rect_to_screen(self.hwnd, anchor);
        self.set_last_popover_kind(Some(PopupKind::ZoomPopover));
        self.deferred_ops.push(DeferredWinOp::TogglePopover {
            kind: PopupKind::ZoomPopover,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(super) fn build_downloads_popover_model(&self) -> DownloadsPopoverModel {
        let mut items: Vec<DownloadFlyoutItem> = Vec::new();
        let mut seen_db_ids = std::collections::HashSet::new();

        let mut live_entries: Vec<(u64, &DownloadTrack)> =
            self.download_rows.iter().map(|(&id, t)| (id, t)).collect();
        live_entries.sort_by_key(|a| std::cmp::Reverse(a.0));
        for (dl_id, track) in live_entries {
            if let Some(db_id) = track.db_row_id {
                seen_db_ids.insert(db_id);
            }
            let progress_percent = track.total_bytes.filter(|&tot| tot > 0).map(|tot| {
                ((track.bytes_received.saturating_mul(100)) / tot).min(100) as u8
            });
            let file_exists = !track.dest_path.is_empty()
                && !is_unc_or_network_path(&track.dest_path)
                && std::path::Path::new(&track.dest_path).exists();
            items.push(DownloadFlyoutItem {
                db_id: track.db_row_id,
                download_id: Some(dl_id),
                filename: track.filename.clone(),
                status: track.status.clone(),
                progress_percent,
                bytes_received: track.bytes_received,
                total_bytes: track.total_bytes,
                dest_path: track.dest_path.clone(),
                file_exists,
            });
        }

        if self.is_private {
            for d in &self.private_completed_downloads {
                let file_exists = !d.dest_path.is_empty()
                    && !is_unc_or_network_path(&d.dest_path)
                    && std::path::Path::new(&d.dest_path).exists();
                items.push(DownloadFlyoutItem {
                    db_id: None,
                    download_id: None,
                    filename: d.filename.clone(),
                    status: d.status.clone(),
                    progress_percent: None,
                    bytes_received: 0,
                    total_bytes: None,
                    dest_path: d.dest_path.clone(),
                    file_exists,
                });
            }
        } else if let Some(ref db) = self.db {
            for d in db.list_downloads(6).unwrap_or_default() {
                if seen_db_ids.contains(&d.id) {
                    continue;
                }
                let cached_len = if !d.dest_path.is_empty()
                    && !is_unc_or_network_path(&d.dest_path)
                {
                    self.cached_download_file_size(&d.dest_path)
                } else {
                    None
                };
                let file_exists = cached_len.is_some();
                let mut bytes_received = d.bytes_received.max(0) as u64;
                let mut total_bytes = d.total_bytes.filter(|&t| t > 0).map(|t| t as u64);
                if bytes_received == 0 && d.status == "completed" {
                    if let Some(len) = cached_len {
                        bytes_received = len;
                        if total_bytes.is_none() && bytes_received > 0 {
                            total_bytes = Some(bytes_received);
                        }
                    }
                }
                items.push(DownloadFlyoutItem {
                    db_id: Some(d.id),
                    download_id: None,
                    filename: d.filename,
                    status: d.status,
                    progress_percent: None,
                    bytes_received,
                    total_bytes,
                    dest_path: d.dest_path,
                    file_exists,
                });
            }
        }

        finalize_downloads_popover_model(items, self.is_private)
    }

    pub(crate) fn on_downloads_clicked(&mut self, anchor: Rect) {
        if self.downloads_completed_until.take().is_some() {
            self.invalidate_rect(self.layout.downloads_btn);
        }
        let model = self.build_downloads_popover_model();
        let kind = PopupKind::DownloadsPopover(model);
        let data = self.build_popover_data(None, Vec::new(), false, false);
        let screen_rect = client_rect_to_screen(self.hwnd, anchor);
        self.set_last_popover_kind(Some(kind.clone()));
        self.last_dl_popover_push = Some(Instant::now());
        self.deferred_ops.push(DeferredWinOp::TogglePopover {
            kind,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(super) fn refresh_downloads_popover_if_open(&mut self) {
        if !matches!(self.last_popover_kind, Some(PopupKind::DownloadsPopover(_)))
            || !self.popup_open_flag.get()
        {
            return;
        }
        let kind = PopupKind::DownloadsPopover(self.build_downloads_popover_model());
        let data = self.build_popover_data(None, Vec::new(), false, false);
        self.set_last_popover_kind(Some(kind.clone()));
        self.deferred_ops.push(DeferredWinOp::RefreshPopover {
            only_kind: Some(kind),
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(super) fn enqueue_permission_request(
        &mut self,
        request_id: u64,
        tab_id: TabId,
        origin: String,
        permission: String,
    ) {
        let req = PendingPermissionUi {
            request_id,
            tab_id,
            origin,
            permission,
        };
        if self.is_minimized
            || unsafe { IsIconic(self.hwnd).as_bool() }
            || self.active_permission_request.is_some()
            || self.url_edit_active
            || self.popup_open_flag.get()
        {
            self.pending_permission_queue.push_back(req);
            return;
        }
        self.show_permission_popover(req);
    }

    pub(super) fn show_permission_popover(&mut self, req: PendingPermissionUi) {
        let model = PermissionPopoverModel {
            request_id: req.request_id,
            origin: req.origin.clone(),
            permission_label: permission_label_tr(&req.permission).to_string(),
            permission: req.permission.clone(),
            is_private: self.is_private,
        };
        self.active_permission_request = Some(req);
        let anchor_client = if !self.layout.url_box.is_empty() {
            Rect::new(self.layout.url_box.x, self.layout.url_box.y, 1, self.layout.url_box.h)
        } else {
            Rect::new(
                scale_px(12, self.dpi_scale),
                scale_px(40, self.dpi_scale),
                1,
                1,
            )
        };
        let screen_rect = client_rect_to_screen(self.hwnd, anchor_client);
        let kind = PopupKind::PermissionPopover(model);
        let data = self.build_popover_data(None, Vec::new(), false, false);
        self.set_last_popover_kind(Some(kind.clone()));
        self.deferred_ops.push(DeferredWinOp::ShowPopover {
            kind,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(super) fn show_next_permission_popover(&mut self) {
        if self.is_minimized
            || unsafe { IsIconic(self.hwnd).as_bool() }
            || self.active_permission_request.is_some()
            || self.last_popover_kind.is_some()
        {
            return;
        }
        let (next_live, skipped_ids) = pop_next_live_permission(
            &mut self.pending_permission_queue,
            |tab_id| {
                self.session
                    .tab(tab_id)
                    .is_some_and(|t| t.lifecycle != TabLifecycleState::Sleeping)
            },
        );
        for req_id in skipped_ids {
            let _ = self
                .webview
                .resolve_permission(req_id, PermissionDecision::Dismiss);
        }
        if let Some(next) = next_live {
            self.show_permission_popover(next);
        }
    }

    pub(super) fn clear_pending_permissions_for_tabs(&mut self, tab_ids: &[TabId]) {
        if tab_ids.is_empty() {
            return;
        }
        let Some(cleared_active) = prune_permissions_for_tabs(
            &mut self.active_permission_request,
            &mut self.pending_permission_queue,
            tab_ids,
        ) else {
            return;
        };
        let showing_active = matches!(
            self.last_popover_kind,
            Some(PopupKind::PermissionPopover(ref p)) if p.request_id == cleared_active.request_id
        );
        if showing_active {
            self.set_last_popover_kind(None);
            self.deferred_ops.push(DeferredWinOp::HidePopover);
        }
        if !self.pending_permission_queue.is_empty()
            && (showing_active || self.last_popover_kind.is_none())
        {
            self.show_next_permission_popover();
        }
    }

    pub(super) fn clear_all_pending_permissions(&mut self) {
        self.pending_permission_queue.clear();
        self.active_permission_request = None;
        if matches!(
            self.last_popover_kind,
            Some(PopupKind::PermissionPopover(_))
        ) {
            self.set_last_popover_kind(None);
            self.deferred_ops.push(DeferredWinOp::HidePopover);
        }
    }

    pub(super) fn handle_permission_expired(&mut self, request_id: u64) {
        self.pending_permission_queue
            .retain(|p| p.request_id != request_id);
        let was_active = self
            .active_permission_request
            .as_ref()
            .is_some_and(|p| p.request_id == request_id);
        if was_active {
            self.active_permission_request = None;
            let showing_this = matches!(
                self.last_popover_kind,
                Some(PopupKind::PermissionPopover(ref p)) if p.request_id == request_id
            );
            if showing_this {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            if showing_this || self.last_popover_kind.is_none() {
                self.show_next_permission_popover();
            }
        }
    }

    pub(crate) fn on_passwords_clicked(&mut self, anchor: Rect) {
        let data = self.build_popover_data(None, Vec::new(), false, true);
        let screen_rect = client_rect_to_screen(self.hwnd, anchor);
        self.set_last_popover_kind(Some(PopupKind::PasswordsPopover));
        self.deferred_ops.push(DeferredWinOp::TogglePopover {
            kind: PopupKind::PasswordsPopover,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(crate) fn open_url_bar_context_menu(
        &mut self,
        screen_x: i32,
        screen_y: i32,
        has_selection: bool,
        has_text: bool,
        can_paste: bool,
        can_copy_clean: bool,
    ) {
        self.pending_hover = None;
        self.deferred_ops
            .push(DeferredWinOp::CancelHoverTimerAndHide);
        let model = UrlBarContextModel {
            has_selection,
            has_text,
            can_paste,
            can_copy_clean,
        };
        let kind = PopupKind::UrlBarContextMenu(model);
        let data = self.build_popover_data(None, Vec::new(), false, false);
        self.set_last_popover_kind(Some(kind.clone()));
        self.deferred_ops.push(DeferredWinOp::ShowPopover {
            kind,
            screen_rect: Rect::new(screen_x, screen_y, 1, 1),
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(super) fn handle_password_capture_candidate(
        &mut self,
        tab_id: TabId,
        origin: String,
        url: String,
        username: String,
        mut password: String,
    ) {
        if self.is_private
            || !self.settings.password_autosave_enabled
            || password.is_empty()
            || !self.session.visible_tab_ids().contains(&tab_id)
        {
            zeroize_string(&mut password);
            return;
        }
        let target_url = if crate::home_page::validate_http_url(&url).is_some() {
            url
        } else if crate::home_page::validate_http_url(&origin).is_some() {
            origin
        } else {
            zeroize_string(&mut password);
            return;
        };
        let Some(host) = extract_domain(&target_url) else {
            zeroize_string(&mut password);
            return;
        };
        if self.settings.is_password_never_save_domain(&host) {
            zeroize_string(&mut password);
            return;
        }
        let mut existing_id: Option<i64> = None;
        if let Some(ref db) = self.db {
            if let Ok(rows) = db.find_passwords_for_url(&target_url) {
                for row in rows {
                    if row.username == username {
                        if let Ok(mut existing_pw) = passwords::decrypt_password(&row.password_blob)
                        {
                            let identical = existing_pw == password;
                            zeroize_string(&mut existing_pw);
                            if identical {
                                zeroize_string(&mut password);
                                return;
                            }
                        }
                        existing_id = Some(row.id);
                        break;
                    }
                }
            }
        }
        let mask_len = password.chars().count().clamp(6, 14);
        let password_mask = "•".repeat(mask_len);
        let is_update = existing_id.is_some();
        self.pending_password_save = Some(PendingPasswordSave {
            host: host.clone(),
            url: target_url,
            username: username.clone(),
            password,
            existing_id,
        });
        let anchor_client = if !self.layout.passwords_btn.is_empty() {
            self.layout.passwords_btn
        } else if !self.layout.url_box.is_empty() {
            self.layout.url_box
        } else {
            Rect::new(self.client_w - 60, 40, 28, 28)
        };
        let screen_rect = client_rect_to_screen(self.hwnd, anchor_client);
        let kind = PopupKind::SavePasswordPopover(SavePasswordModel {
            host,
            username,
            password_mask,
            is_update,
        });
        let data = self.build_popover_data(None, Vec::new(), false, false);
        self.set_last_popover_kind(Some(kind.clone()));
        self.deferred_ops.push(DeferredWinOp::ShowPopover {
            kind,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(crate) fn on_shield_clicked(&mut self, anchor: Rect) {
        let data = self.build_popover_data(None, Vec::new(), false, false);
        let screen_rect = client_rect_to_screen(self.hwnd, anchor);
        self.set_last_popover_kind(Some(PopupKind::ShieldMenu));
        self.deferred_ops.push(DeferredWinOp::TogglePopover {
            kind: PopupKind::ShieldMenu,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(crate) fn on_ram_pill_clicked(&mut self, anchor: Rect) {
        self.request_ram_sample();
        let data = self.build_popover_data(None, Vec::new(), false, false);
        let screen_rect = client_rect_to_screen(self.hwnd, anchor);
        self.set_last_popover_kind(Some(PopupKind::RamMenu));
        self.deferred_ops.push(DeferredWinOp::TogglePopover {
            kind: PopupKind::RamMenu,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(crate) fn on_menu_clicked(&mut self, anchor: Rect) {
        let data = self.build_popover_data(None, Vec::new(), false, false);
        let screen_rect = client_rect_to_screen(self.hwnd, anchor);
        self.set_last_popover_kind(Some(PopupKind::MainMenu));
        self.deferred_ops.push(DeferredWinOp::TogglePopover {
            kind: PopupKind::MainMenu,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(crate) fn on_settings_clicked(&mut self, anchor: Rect) {
        let screen_rect = client_rect_to_screen(self.hwnd, anchor);
        self.last_settings_anchor = screen_rect;
        let kind = PopupKind::SettingsDrawer(SettingsCategory::General);
        let data = self.build_popover_data(None, Vec::new(), false, false);
        self.set_last_popover_kind(Some(kind.clone()));
        self.deferred_ops.push(DeferredWinOp::TogglePopover {
            kind,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(crate) fn on_tab_context_menu(&mut self, tab_id: TabId, client_x: i32, client_y: i32) {
        self.pending_hover = None;
        self.deferred_ops
            .push(DeferredWinOp::CancelHoverTimerAndHide);
        let anchor = client_rect_to_screen(self.hwnd, Rect::new(client_x, client_y, 1, 1));
        let data = self.build_popover_data(Some(tab_id), Vec::new(), false, false);
        let kind = PopupKind::TabContextMenu(tab_id);
        self.set_last_popover_kind(Some(kind.clone()));
        self.deferred_ops.push(DeferredWinOp::ShowPopover {
            kind,
            screen_rect: anchor,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(crate) fn on_nav_history_menu(&mut self, forward: bool, anchor: Rect) {
        if anchor.is_empty() {
            return;
        }
        let focused = self.session.focused_tab_id();
        let entries: Vec<(usize, String)> = self
            .session
            .tab(focused)
            .map(|tab| {
                let len = tab.history.entries.len();
                if len == 0 {
                    return Vec::new();
                }
                let cur = tab.history.index.min(len - 1);
                if forward {
                    (cur + 1..len)
                        .take(12)
                        .map(|i| (i, tab.history.entries[i].clone()))
                        .collect()
                } else {
                    (0..cur)
                        .rev()
                        .take(12)
                        .map(|i| (i, tab.history.entries[i].clone()))
                        .collect()
                }
            })
            .unwrap_or_default();
        if entries.is_empty() {
            return;
        }
        self.pending_hover = None;
        self.deferred_ops
            .push(DeferredWinOp::CancelHoverTimerAndHide);
        let screen_rect = client_rect_to_screen(self.hwnd, anchor);
        let data = self.build_popover_data(None, Vec::new(), false, false);
        let kind = PopupKind::NavHistoryMenu { forward, entries };
        self.set_last_popover_kind(Some(kind.clone()));
        self.deferred_ops.push(DeferredWinOp::ShowPopover {
            kind,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(crate) fn on_workspace_context_menu(&mut self, ws_id: WorkspaceId, anchor: Rect) {
        let Some(ws_name) = self
            .session
            .workspaces()
            .iter()
            .find(|w| w.id == ws_id)
            .map(|w| w.name.clone())
        else {
            return;
        };
        self.pending_hover = None;
        self.deferred_ops
            .push(DeferredWinOp::CancelHoverTimerAndHide);
        let screen_rect = client_rect_to_screen(self.hwnd, anchor);
        let data = self.build_popover_data(None, Vec::new(), false, false);
        let kind = PopupKind::WorkspaceContextMenu {
            workspace_id: ws_id,
            renaming: false,
            name_draft: ws_name,
        };
        self.set_last_popover_kind(Some(kind.clone()));
        self.deferred_ops.push(DeferredWinOp::ShowPopover {
            kind,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(crate) fn on_find_bar_requested(&mut self) {
        let target_vp = self.focused_webview_rect();
        if target_vp.is_empty() {
            return;
        }
        let screen_rect = client_rect_to_screen(self.hwnd, target_vp);
        self.deferred_ops.push(DeferredWinOp::ShowFindBar {
            screen_rect,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(crate) fn on_url_text_changed(&mut self, text: &str) {
        if !self.url_edit_active {
            return;
        }
        self.suggest_gen = self.suggest_gen.wrapping_add(1);
        if text.trim().is_empty() {
            self.pending_autocomplete_query = None;
            self.last_autocomplete_query.clear();
            self.last_autocomplete_base_items.clear();
            self.deferred_ops.push(DeferredWinOp::CancelAutocompleteTimer);
            if matches!(self.last_popover_kind, Some(PopupKind::Autocomplete)) {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            return;
        }
        // F8: Debounce SQLite + tab autocomplete queries by 90ms so fast typing stays silky smooth.
        self.pending_autocomplete_query = Some(text.to_string());
        self.deferred_ops.push(DeferredWinOp::ArmAutocompleteTimer);
    }

    pub(crate) fn run_debounced_url_autocomplete(&mut self) {
        let Some(text) = self.pending_autocomplete_query.take() else {
            return;
        };
        if !self.url_edit_active {
            return;
        }
        let trimmed = text.trim();
        if trimmed.is_empty() {
            self.last_autocomplete_query.clear();
            self.last_autocomplete_base_items.clear();
            if matches!(self.last_popover_kind, Some(PopupKind::Autocomplete)) {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            return;
        }
        let q = fold_tr_unicode(trimmed);
        let mut items: Vec<AutocompleteEntry> = Vec::new();
        let mut seen_urls = std::collections::HashSet::new();

        // 0a. Omnibox instant calculator / unit converter (zero-network).
        if let Some((result, expr)) = crate::url_input::evaluate_omnibox_calc(trimmed) {
            items.push(AutocompleteEntry {
                kind_label: "Hesapla".to_string(),
                title: format!("= {result}"),
                url: expr,
                tab_id: None,
                custom_action: Some(PopupAction::CopyText(result)),
            });
        }

        // 0b. `!` Search bang hints.
        if trimmed.starts_with('!') {
            let has_query_after = trimmed
                .split_once(char::is_whitespace)
                .is_some_and(|(_, rest)| !rest.trim().is_empty());
            for (bang, engine_name, desc) in crate::url_input::matching_search_bangs(trimmed) {
                if items.len() >= 6 {
                    break;
                }
                let action = if has_query_after {
                    let resolved = resolve_omnibox_with_custom(
                        trimmed,
                        self.settings.search_engine,
                        self.settings.custom_search_url.as_deref(),
                    );
                    PopupAction::Navigate(resolved)
                } else {
                    PopupAction::FillUrlEdit(format!("{bang} "))
                };
                items.push(AutocompleteEntry {
                    kind_label: "Kısayol".to_string(),
                    title: format!("{bang} — {engine_name}"),
                    url: desc.to_string(),
                    tab_id: None,
                    custom_action: Some(action),
                });
            }
        }

        // 1. Open tabs across workspaces (up to 3).
        let mut added_tabs = 0usize;
        'tabs: for ws in self.session.workspaces() {
            for tab in &ws.tabs {
                if added_tabs >= 3 || items.len() >= 6 {
                    break 'tabs;
                }
                if tab.url == DEFAULT_NEW_TAB_URL {
                    continue;
                }
                if (fold_tr_unicode(&tab.title).contains(&q)
                    || fold_tr_unicode(&tab.url).contains(&q))
                    && seen_urls.insert(tab.url.clone())
                {
                    items.push(AutocompleteEntry {
                        kind_label: "Sekme".to_string(),
                        title: tab.title.clone(),
                        url: tab.url.clone(),
                        tab_id: Some(tab.id),
                        custom_action: None,
                    });
                    added_tabs += 1;
                }
            }
        }

        // 2. Bookmarks & History from SQLite (skipped in private mode).
        if !self.is_private {
            if let Some(ref db) = self.db {
                if let Ok(rows) = db.autocomplete(trimmed, 6) {
                    for row in rows {
                        if items.len() >= 6 {
                            break;
                        }
                        if seen_urls.insert(row.url.clone()) {
                            let label = match row.kind {
                                AutocompleteKind::Bookmark => "Yer İmi",
                                AutocompleteKind::History => "Geçmiş",
                            };
                            items.push(AutocompleteEntry {
                                kind_label: label.to_string(),
                                title: row.title,
                                url: row.url,
                                tab_id: None,
                                custom_action: None,
                            });
                        }
                    }
                }
            }
        }

        self.last_autocomplete_query = trimmed.to_string();
        self.last_autocomplete_base_items = items.clone();

        // 3. Opt-in background live search suggestions (generation-stamped, 1200ms timeout).
        if self.settings.omnibox_search_suggestions
            && !self.is_private
            && crate::url_input::is_plain_search_suggestion_query(trimmed)
        {
            if let Some(endpoint) = resolve_search_suggestion_endpoint(
                self.settings.search_engine,
                self.settings.custom_search_url.as_deref(),
                trimmed,
            ) {
                self.suggest_gen = self.suggest_gen.wrapping_add(1);
                let gen = self.suggest_gen;
                let query_owned = trimmed.to_string();
                let tx = self.bg_job_tx.clone();
                let wake = Arc::clone(&self.wake_webview_ui);
                let _ = std::thread::Builder::new()
                    .name("anvil-omnibox-suggest".to_string())
                    .spawn(move || {
                        let config = ureq::Agent::config_builder()
                            .timeout_global(Some(Duration::from_millis(1200)))
                            .build();
                        let agent: ureq::Agent = config.into();
                        let suggestions = agent
                            .get(&endpoint)
                            .call()
                            .ok()
                            .and_then(|mut resp| {
                                resp.body_mut()
                                    .with_config()
                                    .limit(32 * 1024)
                                    .read_to_string()
                                    .ok()
                            })
                            .map(|body| {
                                crate::url_input::parse_opensearch_suggestions_json(&body, 4)
                            })
                            .unwrap_or_default();
                        if !suggestions.is_empty() {
                            let _ = tx.send(AsyncBgJobResult::SearchSuggestionsReady {
                                gen,
                                query: query_owned,
                                suggestions,
                            });
                            (wake)();
                        }
                    });
            }
        }

        if items.is_empty() {
            if matches!(self.last_popover_kind, Some(PopupKind::Autocomplete)) {
                self.set_last_popover_kind(None);
                self.deferred_ops.push(DeferredWinOp::HidePopover);
            }
            return;
        }

        let screen_rect = client_rect_to_screen(self.hwnd, self.layout.url_box);
        let data = self.build_popover_data(None, items, false, false);
        self.set_last_popover_kind(Some(PopupKind::Autocomplete));
        self.deferred_ops.push(DeferredWinOp::ShowPopover {
            kind: PopupKind::Autocomplete,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(super) fn merge_remote_search_suggestions(
        &mut self,
        gen: u64,
        query: &str,
        suggestions: Vec<String>,
    ) {
        if gen != self.suggest_gen
            || !self.url_edit_active
            || self.is_private
            || self.last_autocomplete_query != query
            || suggestions.is_empty()
        {
            return;
        }
        let mut items = self.last_autocomplete_base_items.clone();
        let mut seen: std::collections::HashSet<String> = items
            .iter()
            .map(|e| e.title.trim().to_ascii_lowercase())
            .collect();
        let mut added = 0usize;
        for sug in suggestions {
            if added >= 4 || items.len() >= 8 {
                break;
            }
            let key = sug.trim().to_ascii_lowercase();
            if !seen.insert(key) {
                continue;
            }
            let target_url = resolve_omnibox_with_custom(
                &sug,
                self.settings.search_engine,
                self.settings.custom_search_url.as_deref(),
            );
            items.push(AutocompleteEntry {
                kind_label: "Öneri".to_string(),
                title: sug,
                url: format!("{} ile ara", self.settings.search_engine.name()),
                tab_id: None,
                custom_action: Some(PopupAction::Navigate(target_url)),
            });
            added += 1;
        }
        if added == 0 {
            return;
        }
        let screen_rect = client_rect_to_screen(self.hwnd, self.layout.url_box);
        let data = self.build_popover_data(None, items, false, false);
        self.set_last_popover_kind(Some(PopupKind::Autocomplete));
        self.deferred_ops.push(DeferredWinOp::ShowPopover {
            kind: PopupKind::Autocomplete,
            screen_rect,
            data,
            theme_id: self.settings.theme,
            dpi_scale: self.dpi_scale,
        });
    }

    pub(super) fn is_clear_passwords_armed(&self) -> bool {
        self.confirm_clear_passwords_until
            .is_some_and(|until| Instant::now() < until)
    }

    pub(crate) fn dismiss_popups(&mut self) {
        self.pending_hover = None;
        self.hovered_preview_tab = None;
        self.hovered_tooltip_target = HitTarget::None;
        self.confirm_clear_passwords_until = None;
        self.pending_autocomplete_query = None;
        self.pending_password_save = None;
        self.set_last_popover_kind(None);
        self.deferred_ops.push(DeferredWinOp::CancelAutocompleteTimer);
        self.deferred_ops.push(DeferredWinOp::CancelHoverTimerAndHide);
        self.deferred_ops.push(DeferredWinOp::HideAllPopups);
    }

    // ------------------------------------------------------------------
    // WebView2 event draining & periodic maintenance
    // ------------------------------------------------------------------

}
