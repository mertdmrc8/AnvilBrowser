use std::sync::atomic::Ordering;


use crate::chrome_import;
use crate::config::{
    canonical_internal_url, CRASH_PAGE_URL, DOWNLOADS_PAGE_URL, HISTORY_PAGE_URL,
    HOME_PAGE_URL, PASSWORDS_PAGE_URL, SETTINGS_PAGE_URL,
};
use crate::home_page::{self, HomeBookmarkCard, HomeTopSite};
use crate::internal_pages::{
    self, ChromeProfileOption, DownloadPageEntry, DownloadsPageData, HistoryPageData,
    HistoryPageEntry, InternalPageMessage, PasswordPageEntry, PasswordsPageData, SettingsPageData,
    SitePermissionEntry, UpdateBannerState, WorkspaceSummary,
};
use crate::session::{
    TabId, TabLifecycleState,
};
use crate::ui::popups::{PopupAction, PopupKind};
use crate::url_input::extract_domain;



use super::app_core::*;
use super::win32_helpers::*;

pub(crate) fn is_message_allowed_for_route(route: &str, msg: &InternalPageMessage) -> bool {
    let Some(canon) = canonical_internal_url(route) else {
        return false;
    };
    match canon {
        SETTINGS_PAGE_URL => matches!(
            msg,
            InternalPageMessage::Navigate { .. }
                | InternalPageMessage::SetTheme { .. }
                | InternalPageMessage::SetStartupBehavior { .. }
                | InternalPageMessage::SetNewTabBehavior { .. }
                | InternalPageMessage::SetHomepage { .. }
                | InternalPageMessage::SetSearchEngine { .. }
                | InternalPageMessage::SetCustomSearchUrl { .. }
                | InternalPageMessage::SetTabBarPosition { .. }
                | InternalPageMessage::SetSidebarExpanded { .. }
                | InternalPageMessage::SetAnimationSpeed { .. }
                | InternalPageMessage::SetDefaultZoomPercent { .. }
                | InternalPageMessage::SetAutoSleepMinutes { .. }
                | InternalPageMessage::SetWorkspaceGraceSeconds { .. }
                | InternalPageMessage::AddNeverSleepDomain { .. }
                | InternalPageMessage::RemoveNeverSleepDomain { .. }
                | InternalPageMessage::SetToggle { .. }
                | InternalPageMessage::AddWorkspace { .. }
                | InternalPageMessage::RenameWorkspace { .. }
                | InternalPageMessage::DeleteWorkspace { .. }
                | InternalPageMessage::RefreshAdblockLists
                | InternalPageMessage::SetCustomAdblockRules { .. }
                | InternalPageMessage::RemoveAdblockPausedDomain { .. }
                | InternalPageMessage::ResetSitePermission { .. }
                | InternalPageMessage::ImportChromeAll { .. }
                | InternalPageMessage::ImportChromeBookmarksAuto
                | InternalPageMessage::ImportChromeBookmarksHtml
                | InternalPageMessage::ExportBookmarksHtml
                | InternalPageMessage::ImportPasswordsCsv
                | InternalPageMessage::PickDownloadDir
                | InternalPageMessage::ResetDownloadDir
                | InternalPageMessage::CheckForUpdates
                | InternalPageMessage::InstallUpdate
                | InternalPageMessage::CancelUpdateDownload
        ),
        PASSWORDS_PAGE_URL => matches!(
            msg,
            InternalPageMessage::Navigate { .. }
                | InternalPageMessage::SearchPasswords { .. }
                | InternalPageMessage::AddPassword { .. }
                | InternalPageMessage::UpdatePassword { .. }
                | InternalPageMessage::RevealPassword { .. }
                | InternalPageMessage::CopyPassword { .. }
                | InternalPageMessage::DeletePassword { .. }
                | InternalPageMessage::ImportChromeAll { .. }
                | InternalPageMessage::ImportPasswordsCsv
                | InternalPageMessage::ExportPasswordsCsv
                | InternalPageMessage::ClearAllPasswords
        ),
        HISTORY_PAGE_URL => matches!(
            msg,
            InternalPageMessage::Navigate { .. }
                | InternalPageMessage::OpenNewTab { .. }
                | InternalPageMessage::DeleteHistoryItem { .. }
                | InternalPageMessage::ClearBrowsingData { .. }
        ),
        DOWNLOADS_PAGE_URL => matches!(
            msg,
            InternalPageMessage::Navigate { .. }
                | InternalPageMessage::PauseDownload { .. }
                | InternalPageMessage::ResumeDownload { .. }
                | InternalPageMessage::CancelDownload { .. }
                | InternalPageMessage::OpenDownload { .. }
                | InternalPageMessage::RevealDownload { .. }
                | InternalPageMessage::DeleteDownload { .. }
                | InternalPageMessage::ClearDownloads
        ),
        CRASH_PAGE_URL => matches!(
            msg,
            InternalPageMessage::Navigate { .. }
                | InternalPageMessage::ReloadTab
                | InternalPageMessage::GoHome
        ),
        _ => false,
    }
}

pub(crate) fn is_dangerous_download_ext(path: &str) -> bool {
    const DANGEROUS: &[&str] = &[
        "exe", "msi", "bat", "cmd", "ps1", "vbs", "scr", "com", "pif", "lnk", "hta", "js", "jse",
        "wsf", "wsh", "reg", "jar", "msc", "cpl", "dll", "iso", "vhd", "vhdx", "appx", "msix",
        "url", "scf", "vbe", "chm", "msp", "ps1xml", "psm1", "psd1", "inf", "diagcab",
    ];
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| DANGEROUS.contains(&ext.to_ascii_lowercase().as_str()))
}

impl BrowserApp {
    pub(super) fn render_current_home_html(&self) -> String {
        self.render_current_home_html_with_error(None)
    }

    pub(super) fn render_current_home_html_with_error(
        &self,
        initial_error: Option<&str>,
    ) -> String {
        let (bookmarks, groups, raw_top_sites) = if self.is_private {
            (Vec::new(), Vec::new(), Vec::new())
        } else if let Some(ref db) = self.db {
            (
                db.list_bookmarks().unwrap_or_default(),
                db.list_bookmark_groups().unwrap_or_default(),
                db.top_visited_sites(8).unwrap_or_default(),
            )
        } else {
            (Vec::new(), Vec::new(), Vec::new())
        };
        let fav_dir = self.paths.favicons_dir();
        let top_sites: Vec<HomeTopSite> = raw_top_sites
            .into_iter()
            .filter_map(|site| {
                if canonical_internal_url(&site.url).is_some() {
                    return None;
                }
                let domain = extract_domain(&site.url)?;
                if domain.is_empty() {
                    return None;
                }
                let favicon_data_uri = load_home_favicon_data_uri(&fav_dir, &domain);
                let title = if site.title.trim().is_empty() {
                    domain
                } else {
                    site.title
                };
                Some(HomeTopSite {
                    title,
                    url: site.url,
                    favicon_data_uri,
                })
            })
            .collect();
        let cards: Vec<HomeBookmarkCard> = bookmarks
            .into_iter()
            .map(|bm| {
                let domain = extract_domain(&bm.url).unwrap_or_default();
                let favicon_data_uri = if !domain.is_empty() {
                    load_home_favicon_data_uri(&fav_dir, &domain)
                } else {
                    None
                };
                HomeBookmarkCard {
                    url: bm.url,
                    title: bm.title,
                    domain,
                    group_name: bm.group_name,
                    favicon_data_uri,
                }
            })
            .collect();
        home_page::render_home_html_with_options(
            self.theme(),
            self.settings.search_engine.name(),
            &cards,
            &groups,
            &top_sites,
            self.is_private,
            initial_error,
            self.settings.animation_speed,
        )
    }

    pub(super) fn refresh_home_with_error(&mut self, tab_id: TabId, message: &str) {
        let is_target_home = self.loaded_home_tabs.contains(&tab_id)
            && self.session.tab(tab_id).is_some_and(|t| {
                t.lifecycle != TabLifecycleState::Sleeping
                    && canonical_internal_url(&t.url) == Some(HOME_PAGE_URL)
            });
        if is_target_home {
            let html = self.render_current_home_html_with_error(Some(message));
            self.webview.navigate_to_html(tab_id, &html);
        }
        self.refresh_other_home_tabs(tab_id);
    }

    pub(super) fn push_home_error(&mut self, tab_id: TabId, message: &str) {
        let json_msg = serde_json::to_string(message)
            .unwrap_or_else(|_| "\"İşlem tamamlanamadı.\"".to_string())
            .replace("</", "<\\/");
        let js = format!("window.__anvilHomeError&&window.__anvilHomeError({json_msg});");
        self.webview.execute_script(tab_id, &js);
    }

    pub(super) fn open_download_entry(&mut self, id: i64) {
        if let Some(entry) = self
            .db
            .as_ref()
            .and_then(|db| db.list_downloads(500).ok())
            .and_then(|list| list.into_iter().find(|d| d.id == id))
        {
            if entry.status == "completed" && std::path::Path::new(&entry.dest_path).exists() {
                let warn_dangerous = is_dangerous_download_ext(&entry.dest_path);
                self.deferred_ops.push(DeferredWinOp::OpenDownloadConfirmed {
                    path: entry.dest_path,
                    warn_dangerous,
                });
            }
        }
    }

    pub(super) fn internal_page_title(route: &str) -> &'static str {
        match route {
            HOME_PAGE_URL => "Yeni Sekme",
            SETTINGS_PAGE_URL => "Ayarlar",
            PASSWORDS_PAGE_URL => "Şifre Kasası",
            HISTORY_PAGE_URL => "Geçmiş",
            DOWNLOADS_PAGE_URL => "İndirmeler",
            CRASH_PAGE_URL => "Sekme Hata Verdi",
            _ => "AnvilBrowser",
        }
    }

    pub(super) fn render_internal_page(&self, route: &str, tab_id: TabId) -> String {
        let theme = self.theme();
        let status = self.internal_status_msgs.get(route).map(String::as_str);
        match route {
            HOME_PAGE_URL => self.render_current_home_html(),
            SETTINGS_PAGE_URL => {
                let workspaces: Vec<WorkspaceSummary> = self
                    .session
                    .workspaces()
                    .iter()
                    .map(|w| WorkspaceSummary {
                        id: w.id,
                        name: w.name.clone(),
                        badge: w.badge.clone(),
                        tab_count: w.tabs.len(),
                    })
                    .collect();
                let mut site_permissions = Vec::new();
                for (origin, perms) in &self.settings.site_permissions {
                    for (permission, &allowed) in perms {
                        site_permissions.push(SitePermissionEntry {
                            origin: origin.clone(),
                            permission: permission.clone(),
                            allowed,
                        });
                    }
                }
                let (upd_status, avail_ver, upd_busy) = self.update_ui_fields();
                let (release_notes, download_percent) = match &self.update_state {
                    UpdateUiState::Available(info) => {
                        (Some(info.release_notes.clone()), None)
                    }
                    UpdateUiState::Downloading { info, percent } => {
                        (Some(info.release_notes.clone()), *percent)
                    }
                    _ => (None, None),
                };
                let chrome_profiles: Vec<ChromeProfileOption> = if self.is_private {
                    Vec::new()
                } else {
                    chrome_import::detect_all_chrome_profiles()
                        .into_iter()
                        .map(|p| ChromeProfileOption {
                            label: p.display_label(),
                            id: p.id,
                        })
                        .collect()
                };
                let data = SettingsPageData {
                    theme,
                    settings: &self.settings,
                    workspaces: &workspaces,
                    site_permissions: &site_permissions,
                    adblock_refresh_status: self.adblock_refresh_status.as_deref(),
                    adblock_refreshing: self.adblock_refreshing,
                    update: UpdateBannerState {
                        status_text: upd_status,
                        available_version: avail_ver,
                        release_notes,
                        download_percent,
                        busy: upd_busy,
                    },
                    is_private: self.is_private,
                    chrome_all_importing: self.chrome_all_importing,
                    chrome_profiles: &chrome_profiles,
                    status_message: status,
                };
                internal_pages::render_settings_html(&data)
            }
            PASSWORDS_PAGE_URL => {
                let (entries, total_count) = if self.is_private {
                    (Vec::new(), 0)
                } else if let Some(ref db) = self.db {
                    let total = db.count_passwords().unwrap_or(0);
                    let list = db
                        .search_passwords(&self.password_search_query, 500)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|p| PasswordPageEntry {
                            id: p.id,
                            site_name: p.site_name,
                            host: p.host,
                            url: p.url,
                            username: p.username,
                            note: p.note,
                        })
                        .collect();
                    (list, total)
                } else {
                    (Vec::new(), 0)
                };
                let pw_status = status.or(self.password_import_status.as_deref());
                let data = PasswordsPageData {
                    theme,
                    entries: &entries,
                    total_count,
                    search_query: &self.password_search_query,
                    is_private: self.is_private,
                    chrome_all_importing: self.chrome_all_importing,
                    status_message: pw_status,
                    animation_speed: self.settings.animation_speed,
                };
                internal_pages::render_passwords_html(&data)
            }
            HISTORY_PAGE_URL => {
                let entries: Vec<HistoryPageEntry> = if self.is_private {
                    Vec::new()
                } else {
                    self.db
                        .as_ref()
                        .and_then(|db| db.search_history("", 500).ok())
                        .unwrap_or_default()
                        .into_iter()
                        .map(|h| HistoryPageEntry {
                            domain: extract_domain(&h.url).unwrap_or_default(),
                            url: h.url,
                            title: h.title,
                            visit_count: h.visit_count,
                            last_visited_label: format_epoch_label(h.last_visited_ms),
                        })
                        .collect()
                };
                let data = HistoryPageData {
                    theme,
                    entries: &entries,
                    is_private: self.is_private,
                    status_message: status,
                    animation_speed: self.settings.animation_speed,
                };
                internal_pages::render_history_html(&data)
            }
            DOWNLOADS_PAGE_URL => {
                let entries: Vec<DownloadPageEntry> = if self.is_private {
                    Vec::new()
                } else {
                    self.db
                        .as_ref()
                        .and_then(|db| db.list_downloads(200).ok())
                        .unwrap_or_default()
                        .into_iter()
                        .map(|d| {
                            let live = self
                                .download_rows
                                .values()
                                .find(|t| t.db_row_id == Some(d.id));
                            let mut bytes_received = live
                                .map(|l| l.bytes_received)
                                .unwrap_or_else(|| d.bytes_received.max(0) as u64);
                            let mut total_bytes = live
                                .and_then(|l| l.total_bytes)
                                .or_else(|| d.total_bytes.filter(|&t| t > 0).map(|t| t as u64));
                            if bytes_received == 0 && d.status == "completed" {
                                if let Ok(meta) = std::fs::metadata(&d.dest_path) {
                                    bytes_received = meta.len();
                                    if total_bytes.is_none() && bytes_received > 0 {
                                        total_bytes = Some(bytes_received);
                                    }
                                }
                            }
                            let progress_percent =
                                total_bytes.filter(|&tot| tot > 0).map(|tot| {
                                    ((bytes_received.saturating_mul(100)) / tot).min(100) as u8
                                });
                            DownloadPageEntry {
                                id: d.id,
                                url: d.url,
                                filename: d.filename,
                                dest_path: d.dest_path,
                                status: d.status,
                                progress_percent,
                                bytes_received,
                                total_bytes,
                                created_label: format_epoch_label(d.created_ms),
                            }
                        })
                        .collect()
                };
                let data = DownloadsPageData {
                    theme,
                    entries: &entries,
                    is_private: self.is_private,
                    status_message: status,
                    animation_speed: self.settings.animation_speed,
                };
                internal_pages::render_downloads_html(&data)
            }
            CRASH_PAGE_URL => {
                let (url, reason) = self
                    .crashed_tab_info
                    .get(&tab_id)
                    .map(|(u, r)| (u.as_str(), r.as_str()))
                    .unwrap_or(("", "Render süreci beklenmedik şekilde sonlandı."));
                internal_pages::render_crash_html_with_anim(
                    theme,
                    url,
                    reason,
                    self.settings.animation_speed,
                )
            }
            _ => self.render_current_home_html(),
        }
    }

    pub(super) fn refresh_open_home_tabs(&mut self) {
        self.refresh_open_internal_tabs(Some(HOME_PAGE_URL));
    }

    pub(super) fn refresh_other_home_tabs(&mut self, exclude_tab_id: TabId) {
        let targets: Vec<TabId> = self
            .loaded_home_tabs
            .iter()
            .copied()
            .filter(|&tid| {
                if tid == exclude_tab_id {
                    return false;
                }
                let Some(tab) = self.session.tab(tid) else {
                    return false;
                };
                tab.lifecycle != TabLifecycleState::Sleeping
                    && canonical_internal_url(&tab.url) == Some(HOME_PAGE_URL)
            })
            .collect();
        for tid in targets {
            let html = self.render_internal_page(HOME_PAGE_URL, tid);
            self.webview.navigate_to_html(tid, &html);
        }
    }

    pub(super) fn refresh_open_internal_tabs(&mut self, only_route: Option<&str>) {
        let targets: Vec<(TabId, String)> = self
            .loaded_home_tabs
            .iter()
            .copied()
            .filter_map(|tid| {
                let tab = self.session.tab(tid)?;
                if tab.lifecycle == TabLifecycleState::Sleeping {
                    return None;
                }
                let route = canonical_internal_url(&tab.url)?;
                if only_route.is_some_and(|wanted| wanted != route) {
                    return None;
                }
                Some((tid, route.to_string()))
            })
            .collect();
        for (tid, route) in targets {
            let html = self.render_internal_page(&route, tid);
            self.webview.navigate_to_html(tid, &html);
        }
    }

    pub(super) fn open_or_focus_internal_page(&mut self, route: &str) {
        let Some(canon) = canonical_internal_url(route) else {
            return;
        };
        let existing = self.session.workspaces().iter().find_map(|ws| {
            ws.tabs
                .iter()
                .find(|t| canonical_internal_url(&t.url) == Some(canon))
                .map(|t| (ws.id, t.id))
        });
        if let Some((ws_id, tab_id)) = existing {
            if ws_id != self.session.active_workspace_id() {
                self.switch_workspace_by_id(ws_id);
            }
            self.activate_tab_by_id(tab_id);
            self.refresh_open_internal_tabs(Some(canon));
        } else {
            self.open_new_tab(canon.to_string());
        }
    }


    pub(super) fn handle_internal_page_message(
        &mut self,
        tab_id: TabId,
        route: &'static str,
        msg: InternalPageMessage,
        now_ms: u64,
    ) {
        self.internal_status_msgs.remove(route);
        match msg {
            InternalPageMessage::Navigate { url } => {
                if let Some(target_route) = canonical_internal_url(&url) {
                    self.open_or_focus_internal_page(target_route);
                } else {
                    self.navigate_tab(tab_id, &url);
                }
            }
            InternalPageMessage::OpenNewTab { url } => {
                self.open_new_tab(url);
            }
            InternalPageMessage::SetTheme { theme_id } => self.set_theme(theme_id),
            InternalPageMessage::SetStartupBehavior { behavior } => {
                self.settings.startup_behavior = behavior;
                self.save_settings_if_normal();
                self.refresh_settings_popover();
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::SetNewTabBehavior { behavior } => {
                self.settings.new_tab_behavior = behavior;
                self.save_settings_if_normal();
                self.refresh_settings_popover();
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::SetHomepage { url } => {
                let trimmed = url.trim();
                let safe_url = if let Some(canon) = canonical_internal_url(trimmed) {
                    Some(canon.to_string())
                } else if trimmed.eq_ignore_ascii_case("about:blank") {
                    Some("about:blank".to_string())
                } else if let Ok(parsed) = url::Url::parse(trimmed) {
                    matches!(parsed.scheme(), "http" | "https")
                        .then(|| parsed.host_str().is_some().then(|| parsed.to_string()))
                        .flatten()
                } else {
                    None
                };
                if let Some(clean_url) = safe_url {
                    self.settings.homepage_url = clean_url;
                    self.save_settings_if_normal();
                }
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::SetSearchEngine { engine } => {
                self.settings.search_engine = engine;
                self.save_settings_if_normal();
                self.refresh_open_internal_tabs(Some(HOME_PAGE_URL));
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::SetCustomSearchUrl { url } => {
                self.settings.custom_search_url = url;
                self.save_settings_if_normal();
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::SetTabBarPosition { position } => {
                self.handle_popup_action(PopupAction::SetTabBarPosition(position));
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::SetSidebarExpanded { expanded } => {
                self.handle_popup_action(PopupAction::SetSidebarExpanded(expanded));
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::SetAnimationSpeed { speed } => {
                self.set_animation_speed(speed);
            }
            InternalPageMessage::SetDefaultZoomPercent { percent } => {
                self.handle_popup_action(PopupAction::SetDefaultZoomPercent(percent));
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::SetAutoSleepMinutes { minutes } => {
                self.settings.auto_sleep_minutes = minutes;
                self.save_settings_if_normal();
                self.refresh_settings_popover();
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::SetWorkspaceGraceSeconds { seconds } => {
                self.settings.workspace_grace_seconds = seconds;
                self.save_settings_if_normal();
                self.refresh_settings_popover();
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::AddNeverSleepDomain { domain } => {
                if !self.is_private && !domain.is_empty() {
                    self.settings.never_sleep_domains.insert(domain);
                    self.save_settings_if_normal();
                }
                self.refresh_settings_popover();
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::RemoveNeverSleepDomain { domain } => {
                if !self.is_private {
                    self.settings.never_sleep_domains.remove(&domain);
                    self.save_settings_if_normal();
                }
                self.refresh_settings_popover();
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::SetToggle { key, value } => {
                if key == "game_flow_mode" {
                    self.set_game_flow_mode(value);
                    return;
                }
                match key.as_str() {
                    "hover_preview_enabled" => {
                        self.settings.hover_preview_enabled = value;
                        if !value {
                            self.hovered_preview_tab = None;
                            self.pending_hover = None;
                            self.deferred_ops
                                .push(DeferredWinOp::CancelHoverTimerAndHide);
                        }
                    }
                    "show_home_button" => self.settings.show_home_button = value,
                    "show_ram_pill" => self.settings.show_ram_pill = value,
                    "show_workspaces" => self.settings.show_workspaces = value,
                    "adblock_enabled" => {
                        self.settings.adblock_enabled = value;
                        self.adblock_enabled_shared.store(value, Ordering::Release);
                        self.webview.sync_adblock_scripts();
                    }
                    "password_autosave_enabled" => {
                        self.settings.password_autosave_enabled = value;
                        if self.is_private {
                            self.webview.apply_autofill_settings(false, false);
                        } else {
                            self.webview.apply_autofill_settings(
                                self.settings.password_autosave_enabled,
                                self.settings.general_autofill_enabled,
                            );
                        }
                    }
                    "general_autofill_enabled" => {
                        self.settings.general_autofill_enabled = value;
                        if self.is_private {
                            self.webview.apply_autofill_settings(false, false);
                        } else {
                            self.webview.apply_autofill_settings(
                                self.settings.password_autosave_enabled,
                                self.settings.general_autofill_enabled,
                            );
                        }
                    }
                    "clear_history_on_exit" => self.settings.clear_history_on_exit = value,
                    "confirm_close_multiple_tabs" => {
                        self.settings.confirm_close_multiple_tabs = value;
                    }
                    "auto_check_updates" => self.settings.auto_check_updates = value,
                    _ => {}
                }
                self.save_settings_if_normal();
                self.sync_layout_and_views();
                self.invalidate();
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::AddWorkspace { name } => {
                self.session.add_workspace(name, now_ms);
                self.session_dirty = true;
                self.sync_layout_and_views();
                self.invalidate();
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::RenameWorkspace { id, name } => {
                self.session.rename_workspace(id, name);
                self.session_dirty = true;
                self.invalidate();
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::DeleteWorkspace { id } => {
                let deleted_tabs: Vec<(TabId, Option<String>)> = self
                    .session
                    .workspaces()
                    .iter()
                    .find(|w| w.id == id)
                    .map(|w| {
                        w.tabs
                            .iter()
                            .map(|t| (t.id, t.preview_path.clone()))
                            .collect()
                    })
                    .unwrap_or_default();
                let deleted_tab_ids: Vec<TabId> = deleted_tabs.iter().map(|(tid, _)| *tid).collect();
                if self.session.delete_workspace(id, now_ms) {
                    let mut interrupted_any = false;
                    for (tid, preview_path) in &deleted_tabs {
                        let tid = *tid;
                        for track in self.download_rows.values() {
                            if track.tab_id == tid && track.in_progress {
                                interrupted_any = true;
                                if !self.is_private {
                                    if let (Some(ref db), Some(row_id)) = (&self.db, track.db_row_id) {
                                        let _ = db.update_download_progress(
                                            row_id,
                                            track.bytes_received as i64,
                                            track.total_bytes.map(|t| t as i64),
                                        );
                                        let _ = db.update_download_status(row_id, "interrupted");
                                    }
                                }
                            }
                        }
                        self.sleep.cancel_grace(tid);
                        self.webview.cancel_downloads_for_tab(tid);
                        self.webview.close_tab(tid);
                        self.loaded_home_tabs.remove(&tid);
                        self.tab_favicons.remove(&tid);
                        self.crashed_tab_info.remove(&tid);
                        self.tab_status_text.remove(&tid);
                        self.tab_loading_progress.remove(&tid);
                        self.pending_nav_dir.remove(&tid);
                        self.download_rows.retain(|_, track| track.tab_id != tid);
                        if let Some(path) = preview_path {
                            let _ = std::fs::remove_file(path);
                        }
                    }
                    self.session_dirty = true;
                    self.sync_layout_and_views();
                    self.ensure_visible_tabs_mounted();
                    self.load_cached_favicons_for_active_workspace();
                    self.sync_url_display();
                    if interrupted_any {
                        self.refresh_downloads_popover_if_open();
                        self.refresh_open_internal_tabs(Some(DOWNLOADS_PAGE_URL));
                    }
                    self.invalidate();
                    self.clear_pending_permissions_for_tabs(&deleted_tab_ids);
                }
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::RefreshAdblockLists => self.start_adblock_refresh_background(),
            InternalPageMessage::SetCustomAdblockRules { rules } => {
                self.settings.custom_adblock_rules = rules.clone();
                if let Ok(mut guard) = self.adblock_shared.write() {
                    guard.apply_custom_rules(&rules);
                }
                self.webview.sync_adblock_scripts();
                self.save_settings_if_normal();
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::RemoveAdblockPausedDomain { domain } => {
                self.handle_popup_action(PopupAction::RemoveAdblockPausedDomain(domain));
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::ResetSitePermission { origin, permission } => {
                if let Some(map) = self.settings.site_permissions.get_mut(&origin) {
                    map.remove(&permission);
                    if map.is_empty() {
                        self.settings.site_permissions.remove(&origin);
                    }
                }
                self.seen_permissions.remove(&(origin.clone(), permission.clone()));
                self.webview.set_site_permission(&origin, &permission, None);
                self.webview.reset_profile_permission(&origin, &permission);
                self.save_settings_if_normal();
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::ImportChromeAll { profile_id } => {
                self.start_chrome_all_import_background(profile_id);
            }
            InternalPageMessage::ImportChromeBookmarksAuto => {
                if !self.is_private {
                    let profiles = chrome_import::detect_all_chrome_profiles();
                    let bm_profiles: Vec<&chrome_import::ChromeProfileDir> =
                        profiles.iter().filter(|p| p.has_bookmarks).collect();
                    let mut chosen: Option<(&chrome_import::ChromeProfileDir, Vec<chrome_import::ImportedBookmark>)> = None;
                    let mut warnings = Vec::new();
                    let mut found_any = false;
                    for profile in &bm_profiles {
                        let (items, read_any, bm_warnings) =
                            chrome_import::import_bookmarks_from_profile(profile);
                        if read_any {
                            found_any = true;
                        }
                        if !items.is_empty() {
                            chosen = Some((profile, items));
                            break;
                        }
                        for w in bm_warnings {
                            warnings.push(format!("{} ({}): {w}", profile.browser_name, profile.profile_name));
                        }
                    }

                    if let Some((profile, items)) = chosen {
                        if let Some(ref db) = self.db {
                            match db.import_bookmarks(&items, now_ms as i64) {
                                Ok((ins, upd)) => {
                                    self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                                        title: "Yer İmi İçe Aktarma".to_string(),
                                        text: format!(
                                            "{} ({}) yer imleri aktarıldı: {ins} yeni, {upd} güncellendi.",
                                            profile.browser_name, profile.profile_name
                                        ),
                                        is_error: false,
                                    });
                                }
                                Err(err) => {
                                    self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                                        title: "Yer İmi İçe Aktarma Hatası".to_string(),
                                        text: format!("Veritabanı hatası:\n{err}"),
                                        is_error: true,
                                    });
                                }
                            }
                            self.refresh_bookmark_state_cache();
                            self.refresh_open_home_tabs();
                            self.invalidate();
                        }
                    } else if found_any && !warnings.is_empty() {
                        self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                            title: "Yer İmi İçe Aktarma".to_string(),
                            text: format!(
                                "Bulunan yer imi dosyaları okunamadı:\n{}",
                                warnings.join("\n")
                            ),
                            is_error: false,
                        });
                    } else if found_any {
                        let list = bm_profiles
                            .iter()
                            .map(|p| format!("• {}", p.display_label()))
                            .collect::<Vec<_>>()
                            .join("\n");
                        self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                            title: "Yer İmi İçe Aktarma".to_string(),
                            text: format!(
                                "Yer imi dosyası bulundu ancak içe aktarılabilir (http/https) yer imi kaydı yok:\n{list}\n\nTarayıcınızdan HTML olarak dışa aktarabilir (Ctrl+Shift+O → Yer İmlerini Dışa Aktar) veya 'HTML İçe Aktar' düğmesiyle başka bir Bookmarks JSON / HTML dosyası seçebilirsiniz."
                            ),
                            is_error: false,
                        });
                    } else {
                        let detail = if profiles.is_empty() {
                            "Bilgisayarda otomatik Chromium tarayıcı profili (Chrome, Edge, Brave, Vivaldi, Chromium, Yandex, Opera, Opera GX) bulunamadı.".to_string()
                        } else {
                            let list = profiles
                                .iter()
                                .map(|p| format!("• {}", p.display_label()))
                                .collect::<Vec<_>>()
                                .join("\n");
                            format!(
                                "Taranan profillerde yer imi dosyası (Bookmarks / Account Bookmarks) bulunamadı:\n{list}"
                            )
                        };
                        self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                            title: "Yer İmi İçe Aktarma".to_string(),
                            text: format!(
                                "{detail}\n\nTarayıcınızdan HTML olarak dışa aktarabilir (Ctrl+Shift+O → Yer İmlerini Dışa Aktar) veya 'HTML İçe Aktar' düğmesiyle doğrudan Bookmarks JSON / HTML dosyasını seçebilirsiniz."
                            ),
                            is_error: false,
                        });
                    }
                    self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
                }
            }
            InternalPageMessage::ImportChromeBookmarksHtml => {
                if !self.is_private {
                    self.deferred_ops.push(DeferredWinOp::PickBookmarksAndImport);
                }
            }
            InternalPageMessage::ExportBookmarksHtml => {
                if !self.is_private {
                    self.deferred_ops.push(DeferredWinOp::ExportBookmarksHtml);
                }
            }
            InternalPageMessage::PickDownloadDir => {
                let reopen_drawer = matches!(
                    self.last_popover_kind,
                    Some(PopupKind::SettingsDrawer(_))
                ) && self.popup_open_flag.get();
                self.deferred_ops
                    .push(DeferredWinOp::PickDownloadDir { reopen_drawer });
            }
            InternalPageMessage::ResetDownloadDir => {
                self.handle_popup_action(PopupAction::ResetDownloadDir);
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::CheckForUpdates => self.start_update_check(false),
            InternalPageMessage::InstallUpdate => self.start_update_install(),
            InternalPageMessage::CancelUpdateDownload => {
                self.update_cancel.store(true, Ordering::Release);
            }
            InternalPageMessage::SearchPasswords { query } => {
                self.password_search_query = query;
                self.refresh_open_internal_tabs(Some(PASSWORDS_PAGE_URL));
            }
            InternalPageMessage::AddPassword {
                site_name,
                url,
                username,
                mut password,
                note,
            } => {
                if !self.is_private {
                    self.password_import_status = None;
                    if let Some(ref db) = self.db {
                        match db.upsert_single_password(
                            &site_name,
                            &url,
                            &username,
                            &password,
                            &note,
                            now_ms as i64,
                        ) {
                            Ok(_) => {
                                self.internal_status_msgs.insert(
                                    PASSWORDS_PAGE_URL,
                                    "Şifre kaydedildi.".to_string(),
                                );
                            }
                            Err(err) => {
                                self.internal_status_msgs.insert(
                                    PASSWORDS_PAGE_URL,
                                    format!("Kaydetme hatası: {err}"),
                                );
                            }
                        }
                    }
                    zeroize_string(&mut password);
                    self.refresh_password_match_cache();
                    self.refresh_open_internal_tabs(Some(PASSWORDS_PAGE_URL));
                }
            }
            InternalPageMessage::UpdatePassword {
                id,
                site_name,
                url,
                username,
                mut password,
                note,
            } => {
                if !self.is_private {
                    self.password_import_status = None;
                    if let Some(ref db) = self.db {
                        let msg = match db.update_password_by_id(
                            id,
                            &site_name,
                            &url,
                            &username,
                            password.as_deref(),
                            &note,
                            now_ms as i64,
                        ) {
                            Ok(true) => "Şifre güncellendi.".to_string(),
                            Ok(false) => "Güncellenecek şifre bulunamadı.".to_string(),
                            Err(err) => format!("Güncelleme hatası: {err}"),
                        };
                        self.internal_status_msgs.insert(PASSWORDS_PAGE_URL, msg);
                    }
                    if let Some(ref mut p) = password {
                        zeroize_string(p);
                    }
                    self.refresh_password_match_cache();
                    self.refresh_open_internal_tabs(Some(PASSWORDS_PAGE_URL));
                }
            }
            InternalPageMessage::RevealPassword { id } => {
                let on_passwords_route = self
                    .session
                    .tab(tab_id)
                    .and_then(|t| canonical_internal_url(&t.url))
                    == Some(PASSWORDS_PAGE_URL);
                if !self.is_private && on_passwords_route {
                    let action = VaultGatedAction::RevealPassword { tab_id, id };
                    if self.is_vault_unlocked() {
                        self.execute_vault_gated_action(action);
                    } else {
                        self.deferred_ops.push(DeferredWinOp::VerifyVaultAndRun(action));
                    }
                }
            }
            InternalPageMessage::CopyPassword { id } => {
                if !self.is_private {
                    let action = VaultGatedAction::CopyPassword {
                        tab_id: Some(tab_id),
                        id,
                        from_popover: false,
                    };
                    if self.is_vault_unlocked() {
                        self.execute_vault_gated_action(action);
                    } else {
                        self.deferred_ops.push(DeferredWinOp::VerifyVaultAndRun(action));
                    }
                }
            }
            InternalPageMessage::DeletePassword { id } => {
                if !self.is_private {
                    self.password_import_status = None;
                    if let Some(ref db) = self.db {
                        let msg = match db.delete_password(id) {
                            Ok(true) => "Şifre silindi.".to_string(),
                            Ok(false) => "Silinecek şifre bulunamadı.".to_string(),
                            Err(err) => format!("Silme hatası: {err}"),
                        };
                        self.internal_status_msgs.insert(PASSWORDS_PAGE_URL, msg);
                    }
                    self.refresh_password_match_cache();
                    self.refresh_open_internal_tabs(Some(PASSWORDS_PAGE_URL));
                }
            }
            InternalPageMessage::ImportPasswordsCsv => {
                if !self.is_private {
                    self.deferred_ops.push(DeferredWinOp::PickCsvAndImport);
                }
            }
            InternalPageMessage::ExportPasswordsCsv => {
                if !self.is_private {
                    if self.is_vault_unlocked() {
                        self.deferred_ops.push(DeferredWinOp::ExportPasswordsCsv);
                    } else {
                        self.deferred_ops.push(DeferredWinOp::VerifyVaultAndRun(
                            VaultGatedAction::ExportPasswordsCsv,
                        ));
                    }
                }
            }
            InternalPageMessage::ClearAllPasswords => {
                if !self.is_private {
                    self.password_import_status = None;
                    if let Some(ref db) = self.db {
                        let msg = match db.clear_passwords() {
                            Ok(n) => format!("{n} şifre silindi."),
                            Err(err) => format!("Silme hatası: {err}"),
                        };
                        self.internal_status_msgs.insert(PASSWORDS_PAGE_URL, msg);
                    }
                    self.refresh_password_match_cache();
                    self.refresh_open_internal_tabs(Some(PASSWORDS_PAGE_URL));
                }
            }
            InternalPageMessage::DeleteHistoryItem { url } => {
                if !self.is_private {
                    if let Some(ref db) = self.db {
                        let _ = db.delete_history_entry(&url);
                    }
                    self.refresh_open_internal_tabs(Some(HISTORY_PAGE_URL));
                }
            }
            InternalPageMessage::ClearBrowsingData {
                history,
                cookies,
                cache,
            } => {
                if history && !self.is_private {
                    if let Some(ref db) = self.db {
                        let _ = db.clear_history();
                    }
                }
                self.webview.clear_browsing_data(cookies, cache, history);
                self.internal_status_msgs.insert(
                    HISTORY_PAGE_URL,
                    "Seçili tarama verileri temizlendi.".to_string(),
                );
                self.refresh_open_internal_tabs(Some(HISTORY_PAGE_URL));
            }
            InternalPageMessage::PauseDownload { id } => {
                if let Some((&dl_id, _)) = self
                    .download_rows
                    .iter()
                    .find(|(_, t)| t.db_row_id == Some(id))
                {
                    let _ = self.webview.pause_download(dl_id);
                }
            }
            InternalPageMessage::ResumeDownload { id } => {
                if let Some((&dl_id, _)) = self
                    .download_rows
                    .iter()
                    .find(|(_, t)| t.db_row_id == Some(id))
                {
                    let _ = self.webview.resume_download(dl_id);
                }
            }
            InternalPageMessage::CancelDownload { id } => {
                if let Some((&dl_id, _)) = self
                    .download_rows
                    .iter()
                    .find(|(_, t)| t.db_row_id == Some(id))
                {
                    let _ = self.webview.cancel_download(dl_id);
                }
            }
            InternalPageMessage::OpenDownload { id } => {
                self.open_download_entry(id);
            }
            InternalPageMessage::RevealDownload { id } => {
                if let Some(entry) = self
                    .db
                    .as_ref()
                    .and_then(|db| db.list_downloads(500).ok())
                    .and_then(|list| list.into_iter().find(|d| d.id == id))
                {
                    let _ = shell_reveal_in_explorer(&entry.dest_path);
                }
            }
            InternalPageMessage::DeleteDownload { id } => {
                if !self.is_private {
                    let active_dl_id = self
                        .download_rows
                        .iter()
                        .find(|(_, t)| t.db_row_id == Some(id))
                        .map(|(&dl_id, _)| dl_id);
                    if let Some(dl_id) = active_dl_id {
                        let _ = self.webview.cancel_download(dl_id);
                    }
                    if let Some(ref db) = self.db {
                        let _ = db.delete_download(id);
                    }
                    self.refresh_open_internal_tabs(Some(DOWNLOADS_PAGE_URL));
                }
            }
            InternalPageMessage::ClearDownloads => {
                if !self.is_private {
                    if let Some(ref db) = self.db {
                        let _ = db.clear_downloads();
                    }
                    self.has_any_downloads = self.download_rows.values().any(|d| d.in_progress);
                    self.sync_layout_and_views();
                    self.invalidate();
                    self.refresh_open_internal_tabs(Some(DOWNLOADS_PAGE_URL));
                }
            }
            InternalPageMessage::ReloadTab => self.reload_tab_by_id(tab_id, false),
            InternalPageMessage::GoHome => {
                self.crashed_tab_info.remove(&tab_id);
                let home = self.settings.resolved_homepage_url();
                self.navigate_tab(tab_id, &home);
            }
        }
    }

}
