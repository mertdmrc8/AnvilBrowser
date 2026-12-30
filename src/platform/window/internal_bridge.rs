use std::sync::atomic::Ordering;


use crate::chrome_import;
use crate::config::{
    canonical_internal_url, CRASH_PAGE_URL, DOWNLOADS_PAGE_URL, HISTORY_PAGE_URL,
    HOME_PAGE_URL, PASSWORDS_PAGE_URL, SETTINGS_PAGE_URL,
};
use crate::home_page::{self, HomeBookmarkCard};
use crate::internal_pages::{
    self, DownloadPageEntry, DownloadsPageData, HistoryPageData, HistoryPageEntry,
    InternalPageMessage, PasswordPageEntry, PasswordsPageData, SettingsPageData,
    SitePermissionEntry, UpdateBannerState, WorkspaceSummary,
};
use crate::passwords::{self};
use crate::session::{
    TabId, TabLifecycleState,
};
use crate::ui::popups::PopupAction;
use crate::updater::{self};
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
                | InternalPageMessage::SetHomepage { .. }
                | InternalPageMessage::SetSearchEngine { .. }
                | InternalPageMessage::SetCustomSearchUrl { .. }
                | InternalPageMessage::SetTabBarPosition { .. }
                | InternalPageMessage::SetSidebarExpanded { .. }
                | InternalPageMessage::SetDefaultZoomPercent { .. }
                | InternalPageMessage::SetToggle { .. }
                | InternalPageMessage::AddWorkspace { .. }
                | InternalPageMessage::RenameWorkspace { .. }
                | InternalPageMessage::DeleteWorkspace { .. }
                | InternalPageMessage::RefreshAdblockLists
                | InternalPageMessage::SetCustomAdblockRules { .. }
                | InternalPageMessage::RemoveAdblockPausedDomain { .. }
                | InternalPageMessage::ResetSitePermission { .. }
                | InternalPageMessage::ImportChromeBookmarksAuto
                | InternalPageMessage::ImportChromeBookmarksHtml
                | InternalPageMessage::ExportBookmarksHtml
                | InternalPageMessage::PickDownloadDir
                | InternalPageMessage::ResetDownloadDir
                | InternalPageMessage::CheckForUpdates
                | InternalPageMessage::InstallUpdate
                | InternalPageMessage::CancelUpdateDownload
        ),
        PASSWORDS_PAGE_URL => matches!(
            msg,
            InternalPageMessage::Navigate { .. }
                | InternalPageMessage::AddPassword { .. }
                | InternalPageMessage::UpdatePassword { .. }
                | InternalPageMessage::RevealPassword { .. }
                | InternalPageMessage::CopyPassword { .. }
                | InternalPageMessage::DeletePassword { .. }
                | InternalPageMessage::ImportPasswordsCsv
                | InternalPageMessage::ExportPasswordsCsv
                | InternalPageMessage::ClearAllPasswords
        ),
        HISTORY_PAGE_URL => matches!(
            msg,
            InternalPageMessage::Navigate { .. }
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

fn is_dangerous_download_ext(path: &str) -> bool {
    const DANGEROUS: &[&str] = &[
        "exe", "msi", "bat", "cmd", "ps1", "vbs", "scr", "com", "pif", "lnk",
    ];
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| DANGEROUS.contains(&ext.to_ascii_lowercase().as_str()))
}

impl BrowserApp {
    pub(super) fn render_current_home_html(&self) -> String {
        let (bookmarks, groups) = if self.is_private {
            (Vec::new(), Vec::new())
        } else if let Some(ref db) = self.db {
            (
                db.list_bookmarks().unwrap_or_default(),
                db.list_bookmark_groups().unwrap_or_default(),
            )
        } else {
            (Vec::new(), Vec::new())
        };
        let fav_dir = self.paths.favicons_dir();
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
        home_page::render_home_html(
            self.theme(),
            self.settings.search_engine.name(),
            &cards,
            &groups,
            self.is_private,
        )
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
        let status = self.internal_status_msg.as_deref();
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
                };
                internal_pages::render_settings_html(&data)
            }
            PASSWORDS_PAGE_URL => {
                let entries: Vec<PasswordPageEntry> = if self.is_private {
                    Vec::new()
                } else {
                    self.db
                        .as_ref()
                        .and_then(|db| db.list_passwords(500).ok())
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
                        .collect()
                };
                let pw_status = self.password_import_status.as_deref().or(status);
                let data = PasswordsPageData {
                    theme,
                    entries: &entries,
                    status_message: pw_status,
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
                    status_message: status,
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
                            let bytes_received = live.map(|l| l.bytes_received).unwrap_or(0);
                            let total_bytes = live.and_then(|l| l.total_bytes);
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
                    status_message: status,
                };
                internal_pages::render_downloads_html(&data)
            }
            CRASH_PAGE_URL => {
                let (url, reason) = self
                    .crashed_tab_info
                    .get(&tab_id)
                    .map(|(u, r)| (u.as_str(), r.as_str()))
                    .unwrap_or(("", "Render süreci beklenmedik şekilde sonlandı."));
                internal_pages::render_crash_html(theme, url, reason)
            }
            _ => self.render_current_home_html(),
        }
    }

    pub(super) fn refresh_open_home_tabs(&mut self) {
        self.refresh_open_internal_tabs(Some(HOME_PAGE_URL));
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
        msg: InternalPageMessage,
        now_ms: u64,
    ) {
        self.internal_status_msg = None;
        match msg {
            InternalPageMessage::Navigate { url } => {
                if let Some(route) = canonical_internal_url(&url) {
                    self.open_or_focus_internal_page(route);
                } else {
                    self.navigate_tab(tab_id, &url);
                }
            }
            InternalPageMessage::SetTheme { theme_id } => self.set_theme(theme_id),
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
            InternalPageMessage::SetDefaultZoomPercent { percent } => {
                self.handle_popup_action(PopupAction::SetDefaultZoomPercent(percent));
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::SetToggle { key, value } => {
                match key.as_str() {
                    "hover_preview_enabled" => self.settings.hover_preview_enabled = value,
                    "show_home_button" => self.settings.show_home_button = value,
                    "show_ram_pill" => self.settings.show_ram_pill = value,
                    "show_workspaces" => self.settings.show_workspaces = value,
                    "game_flow_mode" => self.settings.game_flow_mode = value,
                    "adblock_enabled" => {
                        self.settings.adblock_enabled = value;
                        self.adblock_enabled_shared.store(value, Ordering::Release);
                        self.webview.sync_adblock_scripts();
                    }
                    "password_autosave_enabled" => {
                        self.settings.password_autosave_enabled = value;
                        self.webview.apply_autofill_settings(
                            self.settings.password_autosave_enabled,
                            self.settings.general_autofill_enabled,
                        );
                    }
                    "general_autofill_enabled" => {
                        self.settings.general_autofill_enabled = value;
                        self.webview.apply_autofill_settings(
                            self.settings.password_autosave_enabled,
                            self.settings.general_autofill_enabled,
                        );
                    }
                    "clear_history_on_exit" => self.settings.clear_history_on_exit = value,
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
                let deleted_tab_ids: Vec<TabId> = self
                    .session
                    .workspaces()
                    .iter()
                    .find(|w| w.id == id)
                    .map(|w| w.tabs.iter().map(|t| t.id).collect())
                    .unwrap_or_default();
                if self.session.delete_workspace(id, now_ms) {
                    for tid in deleted_tab_ids {
                        self.sleep.cancel_grace(tid);
                        self.webview.close_tab(tid);
                        self.loaded_home_tabs.remove(&tid);
                        self.tab_favicons.remove(&tid);
                        self.crashed_tab_info.remove(&tid);
                        self.tab_status_text.remove(&tid);
                        self.tab_loading_progress.remove(&tid);
                        self.pending_nav_dir.remove(&tid);
                        self.download_rows.retain(|_, track| track.tab_id != tid);
                    }
                    self.session_dirty = true;
                    self.sync_layout_and_views();
                    self.ensure_visible_tabs_mounted();
                    self.load_cached_favicons_for_active_workspace();
                    self.sync_url_display();
                    self.invalidate();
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
            InternalPageMessage::ImportChromeBookmarksAuto => {
                if !self.is_private {
                    if let Some(path) = chrome_import::detect_chrome_bookmarks_file() {
                        match std::fs::read_to_string(&path)
                            .map_err(|e| e.to_string())
                            .and_then(|raw| chrome_import::parse_chrome_bookmarks_json(&raw))
                        {
                            Ok(items) => {
                                if let Some(ref db) = self.db {
                                    match db.import_bookmarks(&items, now_ms as i64) {
                                        Ok((ins, upd)) => {
                                            self.deferred_ops.push(
                                                DeferredWinOp::ShowMessageBox {
                                                    title: "Yer İmi İçe Aktarma".to_string(),
                                                    text: format!(
                                                        "Chrome/Edge yer imleri aktarıldı: {ins} yeni, {upd} güncellendi."
                                                    ),
                                                    is_error: false,
                                                },
                                            );
                                        }
                                        Err(err) => {
                                            self.deferred_ops.push(
                                                DeferredWinOp::ShowMessageBox {
                                                    title: "Yer İmi İçe Aktarma Hatası"
                                                        .to_string(),
                                                    text: format!("Veritabanı hatası:\n{err}"),
                                                    is_error: true,
                                                },
                                            );
                                        }
                                    }
                                }
                                self.refresh_open_home_tabs();
                            }
                            Err(err) => {
                                self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                                    title: "Yer İmi İçe Aktarma".to_string(),
                                    text: format!("Chrome yer imleri okunamadı:\n{err}"),
                                    is_error: false,
                                });
                            }
                        }
                    } else {
                        self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                            title: "Yer İmi İçe Aktarma".to_string(),
                            text: "Bilgisayarda otomatik Chrome/Edge yer imleri dosyası bulunamadı. 'HTML İçe Aktar' düğmesini kullanabilirsiniz.".to_string(),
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
                self.deferred_ops.push(DeferredWinOp::PickDownloadDir);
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
            InternalPageMessage::AddPassword {
                site_name,
                url,
                username,
                mut password,
                note,
            } => {
                if !self.is_private {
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
                                self.password_import_status =
                                    Some("Şifre kaydedildi.".to_string());
                            }
                            Err(err) => {
                                self.password_import_status =
                                    Some(format!("Kaydetme hatası: {err}"));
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
                    if let Some(ref db) = self.db {
                        let _ = db.update_password_by_id(
                            id,
                            &site_name,
                            &url,
                            &username,
                            password.as_deref(),
                            &note,
                            now_ms as i64,
                        );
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
                    if let Some(rec) = self
                        .db
                        .as_ref()
                        .and_then(|db| db.get_password_by_id(id).ok())
                        .flatten()
                    {
                        if let Ok(mut plain) = passwords::decrypt_password(&rec.password_blob) {
                            let mut json_pw = serde_json::to_string(&plain)
                                .unwrap_or_else(|_| "\"\"".to_string())
                                .replace("</", "<\\/");
                            let mut js = format!(
                                "window.__anvilRevealPassword&&window.__anvilRevealPassword({id},{json_pw});"
                            );
                            if self
                                .session
                                .tab(tab_id)
                                .and_then(|t| canonical_internal_url(&t.url))
                                == Some(PASSWORDS_PAGE_URL)
                            {
                                self.webview.execute_script(tab_id, &js);
                            }
                            zeroize_string(&mut js);
                            zeroize_string(&mut json_pw);
                            zeroize_string(&mut plain);
                        }
                    }
                }
            }
            InternalPageMessage::CopyPassword { id } => {
                if !self.is_private {
                    if let Some(rec) = self
                        .db
                        .as_ref()
                        .and_then(|db| db.get_password_by_id(id).ok())
                        .flatten()
                    {
                        if let Ok(mut plain) = passwords::decrypt_password(&rec.password_blob) {
                            if copy_text_to_clipboard_sensitive(self.hwnd, &plain) {
                                self.last_copied_pw_sha256 =
                                    Some(updater::sha256_hex(plain.as_bytes()));
                                self.deferred_ops.push(DeferredWinOp::ArmClipboardClearTimer);
                            }
                            zeroize_string(&mut plain);
                        }
                    }
                }
            }
            InternalPageMessage::DeletePassword { id } => {
                if !self.is_private {
                    if let Some(ref db) = self.db {
                        let _ = db.delete_password(id);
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
                    self.deferred_ops.push(DeferredWinOp::ExportPasswordsCsv);
                }
            }
            InternalPageMessage::ClearAllPasswords => {
                if !self.is_private {
                    if let Some(ref db) = self.db {
                        let _ = db.clear_passwords();
                    }
                    self.password_import_status = Some("Tüm şifreler silindi.".to_string());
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
                self.internal_status_msg = Some("Seçili tarama verileri temizlendi.".to_string());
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
                if let Some(entry) = self
                    .db
                    .as_ref()
                    .and_then(|db| db.list_downloads(500).ok())
                    .and_then(|list| list.into_iter().find(|d| d.id == id))
                {
                    if entry.status == "completed"
                        && std::path::Path::new(&entry.dest_path).exists()
                    {
                        let warn_dangerous = is_dangerous_download_ext(&entry.dest_path);
                        self.deferred_ops.push(DeferredWinOp::OpenDownloadConfirmed {
                            path: entry.dest_path,
                            warn_dangerous,
                        });
                    }
                }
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
