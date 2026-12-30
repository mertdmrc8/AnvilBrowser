use std::sync::atomic::Ordering;
use std::sync::Arc;


use crate::config::{
    canonical_internal_url, AnimationSpeed, SearchEngine, CRASH_PAGE_URL, DOWNLOADS_PAGE_URL,
    HISTORY_PAGE_URL, HOME_PAGE_URL, PASSWORDS_PAGE_URL, SETTINGS_PAGE_URL,
};
use crate::home_page::{self, HomeBookmarkCard, HomeRenderOptions, HomeTopSite};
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
                | InternalPageMessage::SetSitePermission { .. }
                | InternalPageMessage::ResetSitePermission { .. }
                | InternalPageMessage::OpenDefaultAppsSettings
                | InternalPageMessage::ImportChromeAll { .. }
                | InternalPageMessage::ImportChromeBookmarksAuto { .. }
                | InternalPageMessage::RefreshChromeProfiles
                | InternalPageMessage::ImportChromeBookmarksHtml
                | InternalPageMessage::ExportBookmarksHtml
                | InternalPageMessage::ImportPasswordsCsv
                | InternalPageMessage::PickDownloadDir
                | InternalPageMessage::ResetDownloadDir
                | InternalPageMessage::CheckForUpdates
                | InternalPageMessage::InstallUpdate
                | InternalPageMessage::RestartBrowser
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
                | InternalPageMessage::OpenPasswordSite { .. }
                | InternalPageMessage::ImportChromeAll { .. }
                | InternalPageMessage::RefreshChromeProfiles
                | InternalPageMessage::ImportPasswordsCsv
                | InternalPageMessage::ExportPasswordsCsv
                | InternalPageMessage::ClearAllPasswords
        ),
        HISTORY_PAGE_URL => matches!(
            msg,
            InternalPageMessage::Navigate { .. }
                | InternalPageMessage::OpenNewTab { .. }
                | InternalPageMessage::SearchHistory { .. }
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

pub(crate) fn search_engine_display_label(
    engine: SearchEngine,
    custom_search_url: Option<&str>,
) -> String {
    if let Some(raw) = custom_search_url.map(str::trim).filter(|s| !s.is_empty()) {
        let probe = raw.replace("{query}", "test");
        let parsed = url::Url::parse(&probe)
            .ok()
            .or_else(|| url::Url::parse(&format!("https://{probe}")).ok());
        if let Some(host) = parsed.and_then(|u| u.host_str().map(str::to_string)) {
            let trimmed = host.trim_end_matches('.');
            let clean = trimmed
                .strip_prefix("www.")
                .filter(|rest| rest.contains('.'))
                .unwrap_or(trimmed);
            if !clean.is_empty() {
                return clean.to_string();
            }
        }
        return "Özel Arama".to_string();
    }
    engine.name().to_string()
}

fn escape_js_json_payload(raw: String) -> String {
    raw.replace("</", "<\\/")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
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
    pub(super) fn load_home_favicon_data_uri_cached(
        &self,
        fav_dir: &std::path::Path,
        domain: &str,
    ) -> Option<String> {
        let key = domain.trim().trim_end_matches('.').to_ascii_lowercase();
        if key.is_empty() {
            return None;
        }
        let path = favicon_cache_path(fav_dir, &key);
        let mtime = std::fs::metadata(&path).ok()?.modified().ok()?;
        if let Some((cached_mtime, cached_uri)) = self.home_favicon_cache.borrow().get(&key) {
            if *cached_mtime == mtime {
                return cached_uri.clone();
            }
        }
        let decoded = load_home_favicon_data_uri(fav_dir, &key);
        let mut cache = self.home_favicon_cache.borrow_mut();
        if cache.len() >= MAX_HOME_FAVICON_DATA_URI_CACHE && !cache.contains_key(&key) {
            // Bounded eviction: drop oldest half by mtime to avoid repeated thrashing.
            let mut entries: Vec<(String, std::time::SystemTime)> =
                cache.iter().map(|(k, (t, _))| (k.clone(), *t)).collect();
            entries.sort_by_key(|(_, t)| *t);
            let remove_count = (cache.len() / 2).max(1);
            for (old_key, _) in entries.into_iter().take(remove_count) {
                cache.remove(&old_key);
            }
        }
        cache.insert(key, (mtime, decoded.clone()));
        decoded
    }

    pub(super) fn render_current_home_html(&self) -> String {
        self.render_current_home_html_with_error(None)
    }

    pub(super) fn render_current_home_html_with_error(
        &self,
        initial_error: Option<&str>,
    ) -> String {
        let (bookmarks, groups, raw_top_sites, hidden_top_sites_count) = if self.is_private {
            (Vec::new(), Vec::new(), Vec::new(), 0)
        } else if let Some(ref db) = self.db {
            (
                db.list_bookmarks().unwrap_or_default(),
                db.list_bookmark_groups().unwrap_or_default(),
                db.top_visited_sites(8).unwrap_or_default(),
                db.hidden_speed_dial_count().unwrap_or(0),
            )
        } else {
            (Vec::new(), Vec::new(), Vec::new(), 0)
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
                let favicon_data_uri = self.load_home_favicon_data_uri_cached(&fav_dir, &domain);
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
                    self.load_home_favicon_data_uri_cached(&fav_dir, &domain)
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
        let engine_label = search_engine_display_label(
            self.settings.search_engine,
            self.settings.custom_search_url.as_deref(),
        );
        let effective_anim = if self.settings.game_flow_mode {
            AnimationSpeed::Off
        } else {
            self.settings.animation_speed
        };
        home_page::render_home_html_ex(
            self.theme(),
            &engine_label,
            &cards,
            &groups,
            &top_sites,
            self.is_private,
            initial_error,
            HomeRenderOptions {
                animation_speed: effective_anim,
                game_mode: self.settings.game_flow_mode,
                hidden_top_sites_count,
            },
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

    pub(super) fn build_update_banner_state(&self) -> UpdateBannerState {
        let (upd_status, avail_ver, upd_busy) = self.update_ui_fields();
        let (release_notes, download_percent, restart_ready, integrity_note) =
            match &self.update_state {
                UpdateUiState::Available(info) => {
                    let note = if info.expected_sha256.is_some() {
                        Some("Doğrulama: SHA-256 özeti + Authenticode imza denetimi (imzasız topluluk derlemeleri SHA-256 ile doğrulanır).".to_string())
                    } else {
                        Some("Uyarı: Bu sürümde SHA-256 doğrulama özeti eksik; elle indirme önerilir.".to_string())
                    };
                    (Some(info.release_notes.clone()), None, false, note)
                }
                UpdateUiState::Downloading { info, percent } => {
                    let note = Some("SHA-256 ve Authenticode imza doğrulaması indirildikten sonra çalıştırılacak.".to_string());
                    (Some(info.release_notes.clone()), *percent, false, note)
                }
                UpdateUiState::InstalledPortable { authenticode_signed } => {
                    let note = if *authenticode_signed {
                        Some("Bütünlük: Authenticode dijital imza + SHA-256 doğrulandı.".to_string())
                    } else {
                        Some("Bütünlük: SHA-256 özeti doğrulandı (imzasız topluluk derlemesi).".to_string())
                    };
                    (None, None, true, note)
                }
                _ => (None, None, false, None),
            };
        UpdateBannerState {
            status_text: upd_status,
            available_version: avail_ver,
            release_notes,
            download_percent,
            busy: upd_busy,
            restart_ready,
            integrity_note,
        }
    }

    pub(super) fn build_update_patch_json(&self) -> serde_json::Value {
        let upd = self.build_update_banner_state();
        serde_json::json!({
            "update": {
                "status_text": upd.status_text,
                "available_version": upd.available_version,
                "release_notes": upd.release_notes,
                "download_percent": upd.download_percent,
                "busy": upd.busy,
                "restart_ready": upd.restart_ready,
                "integrity_note": upd.integrity_note,
            }
        })
    }

    pub(super) fn build_site_permissions_patch_json(&self) -> serde_json::Value {
        let mut perms = Vec::new();
        for (origin, map) in &self.settings.site_permissions {
            for (permission, &allowed) in map {
                perms.push(serde_json::json!({
                    "origin": origin,
                    "permission": permission,
                    "label": crate::ui::popups::permission_label_tr(permission),
                    "allowed": allowed,
                }));
            }
        }
        serde_json::json!({ "site_permissions": perms })
    }

    pub(super) fn build_chrome_profiles_patch_json(&self) -> serde_json::Value {
        let profiles: Vec<serde_json::Value> = if self.is_private {
            Vec::new()
        } else {
            self.cached_chrome_profiles
                .iter()
                .map(|p| {
                    serde_json::json!({
                        "id": p.id,
                        "label": p.display_label(),
                    })
                })
                .collect()
        };
        serde_json::json!({
            "chrome_profiles": profiles,
            "chrome_profiles_loading": !self.is_private && self.chrome_profile_scanning,
            "chrome_all_importing": self.chrome_all_importing,
        })
    }

    pub(super) fn patch_open_settings_tabs(&mut self, patch: serde_json::Value) {
        let targets: Vec<TabId> = self
            .loaded_home_tabs
            .iter()
            .copied()
            .filter(|&tid| {
                self.session.tab(tid).is_some_and(|t| {
                    t.lifecycle != TabLifecycleState::Sleeping
                        && canonical_internal_url(&t.url) == Some(SETTINGS_PAGE_URL)
                })
            })
            .collect();
        if targets.is_empty() {
            return;
        }
        let payload = escape_js_json_payload(patch.to_string());
        let js = format!("window.__anvilPatchSettings&&window.__anvilPatchSettings({payload});");
        for tid in targets {
            self.webview.execute_script(tid, &js);
        }
    }

    pub(super) fn refresh_non_settings_internal_tabs(&mut self) {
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
                if route == SETTINGS_PAGE_URL {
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

    pub(super) fn push_passwords_patch(&mut self, tab_id: TabId) {
        self.push_passwords_patch_to_tabs(&[tab_id], None);
    }

    pub(super) fn patch_open_passwords_tabs(&mut self, status_msg: Option<(&str, bool)>) {
        let targets: Vec<TabId> = self
            .loaded_home_tabs
            .iter()
            .copied()
            .filter(|&tid| {
                self.session.tab(tid).is_some_and(|t| {
                    t.lifecycle != TabLifecycleState::Sleeping
                        && canonical_internal_url(&t.url) == Some(PASSWORDS_PAGE_URL)
                })
            })
            .collect();
        if targets.is_empty() {
            return;
        }
        self.push_passwords_patch_to_tabs(&targets, status_msg);
    }

    fn push_passwords_patch_to_tabs(
        &mut self,
        targets: &[TabId],
        status_msg: Option<(&str, bool)>,
    ) {
        let (entries, total_count) = if self.is_private {
            (Vec::new(), 0usize)
        } else if let Some(ref db) = self.db {
            let total = db.count_passwords().unwrap_or(0);
            let list: Vec<serde_json::Value> = db
                .search_passwords(&self.password_search_query, 500)
                .unwrap_or_default()
                .into_iter()
                .map(|p| {
                    let nav_url = internal_pages::password_entry_nav_url(&p.url, &p.host);
                    serde_json::json!({
                        "id": p.id,
                        "site_name": p.site_name,
                        "host": p.host,
                        "url": p.url,
                        "nav_url": nav_url,
                        "username": p.username,
                        "note": p.note,
                    })
                })
                .collect();
            (list, total)
        } else {
            (Vec::new(), 0usize)
        };
        let payload = escape_js_json_payload(serde_json::Value::Array(entries).to_string());
        let mut js = format!(
            "window.__anvilPatchPasswords&&window.__anvilPatchPasswords({payload},{total_count});"
        );
        if let Some((msg, is_err)) = status_msg {
            let msg_json = escape_js_json_payload(
                serde_json::to_string(msg).unwrap_or_else(|_| "\"\"".to_string()),
            );
            let err_js = if is_err { "true" } else { "false" };
            let _ = std::fmt::Write::write_fmt(
                &mut js,
                format_args!(
                    "window.__anvilShowStatus&&window.__anvilShowStatus({msg_json},{err_js});"
                ),
            );
        }
        for &tid in targets {
            self.webview.execute_script(tid, &js);
        }
    }

    pub(super) fn remove_password_row_in_open_tabs(
        &mut self,
        id: i64,
        status_msg: Option<(&str, bool)>,
    ) {
        let targets: Vec<TabId> = self
            .loaded_home_tabs
            .iter()
            .copied()
            .filter(|&tid| {
                self.session.tab(tid).is_some_and(|t| {
                    t.lifecycle != TabLifecycleState::Sleeping
                        && canonical_internal_url(&t.url) == Some(PASSWORDS_PAGE_URL)
                })
            })
            .collect();
        if targets.is_empty() {
            return;
        }
        let remaining_count = if self.is_private {
            0usize
        } else {
            self.db
                .as_ref()
                .and_then(|db| db.count_passwords().ok())
                .unwrap_or(0)
        };
        let mut js = format!(
            "window.__anvilRemovePasswordRow&&window.__anvilRemovePasswordRow({id},{remaining_count});"
        );
        if let Some((msg, is_err)) = status_msg {
            let msg_json = escape_js_json_payload(
                serde_json::to_string(msg).unwrap_or_else(|_| "\"\"".to_string()),
            );
            let err_js = if is_err { "true" } else { "false" };
            let _ = std::fmt::Write::write_fmt(
                &mut js,
                format_args!(
                    "window.__anvilShowStatus&&window.__anvilShowStatus({msg_json},{err_js});"
                ),
            );
        }
        for tid in targets {
            self.webview.execute_script(tid, &js);
        }
    }

    pub(super) fn push_history_patch(&mut self, tab_id: TabId, query: &str) {
        let entries: Vec<serde_json::Value> = if self.is_private {
            Vec::new()
        } else {
            self.db
                .as_ref()
                .and_then(|db| db.search_history(query, 500).ok())
                .unwrap_or_default()
                .into_iter()
                .map(|h| {
                    let domain = extract_domain(&h.url).unwrap_or_default();
                    serde_json::json!({
                        "id": h.id,
                        "url": h.url,
                        "title": h.title,
                        "domain": domain,
                        "visit_count": h.visit_count,
                        "last_visited_label": format_epoch_label(h.last_visited_ms),
                    })
                })
                .collect()
        };
        let payload = escape_js_json_payload(serde_json::Value::Array(entries).to_string());
        let js = format!("window.__anvilPatchHistory&&window.__anvilPatchHistory({payload});");
        self.webview.execute_script(tab_id, &js);
    }

    pub(super) fn remove_history_row_in_open_tabs(&mut self, id: Option<i64>, url: &str) {
        let targets: Vec<TabId> = self
            .loaded_home_tabs
            .iter()
            .copied()
            .filter(|&tid| {
                self.session.tab(tid).is_some_and(|t| {
                    t.lifecycle != TabLifecycleState::Sleeping
                        && canonical_internal_url(&t.url) == Some(HISTORY_PAGE_URL)
                })
            })
            .collect();
        if targets.is_empty() {
            return;
        }
        let arg = match id {
            Some(row_id) if row_id > 0 => row_id.to_string(),
            _ => escape_js_json_payload(
                serde_json::to_string(url).unwrap_or_else(|_| "\"\"".to_string()),
            ),
        };
        let js = format!(
            "window.__anvilRemoveHistoryRow&&window.__anvilRemoveHistoryRow({arg});"
        );
        for tid in targets {
            self.webview.execute_script(tid, &js);
        }
    }

    pub(super) fn render_internal_page(&self, route: &str, tab_id: TabId) -> String {
        let theme = self.theme();
        let status = self.internal_status_msgs.get(route).map(String::as_str);
        let game_mode = self.settings.game_flow_mode;
        let effective_anim = if game_mode {
            AnimationSpeed::Off
        } else {
            self.settings.animation_speed
        };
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
                let update = self.build_update_banner_state();
                let chrome_profiles: Vec<ChromeProfileOption> = if self.is_private {
                    Vec::new()
                } else {
                    self.cached_chrome_profiles
                        .iter()
                        .map(|p| ChromeProfileOption {
                            label: p.display_label(),
                            id: p.id.clone(),
                        })
                        .collect()
                };
                let chrome_profiles_loading = !self.is_private
                    && (!self.chrome_profile_scan_done || self.chrome_profile_scanning);
                let data = SettingsPageData {
                    theme,
                    settings: &self.settings,
                    workspaces: &workspaces,
                    site_permissions: &site_permissions,
                    adblock_refresh_status: self.adblock_refresh_status.as_deref(),
                    adblock_refreshing: self.adblock_refreshing,
                    update,
                    is_private: self.is_private,
                    chrome_all_importing: self.chrome_all_importing,
                    chrome_profiles_loading,
                    chrome_profiles: &chrome_profiles,
                    is_default_browser: is_default_browser(),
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
                    animation_speed: effective_anim,
                    game_mode,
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
                            id: h.id,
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
                    animation_speed: effective_anim,
                    game_mode,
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
                                if let Some(len) = self.cached_download_file_size(&d.dest_path) {
                                    bytes_received = len;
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
                    animation_speed: effective_anim,
                    game_mode,
                };
                internal_pages::render_downloads_html(&data)
            }
            CRASH_PAGE_URL => {
                let (url, reason) = self
                    .crashed_tab_info
                    .get(&tab_id)
                    .map(|(u, r)| (u.as_str(), r.as_str()))
                    .unwrap_or(("", "Render süreci beklenmedik şekilde sonlandı."));
                internal_pages::render_crash_html_with_options(
                    theme,
                    url,
                    reason,
                    effective_anim,
                    game_mode,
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
        if canon == SETTINGS_PAGE_URL || canon == PASSWORDS_PAGE_URL {
            self.trigger_chrome_profile_scan_if_needed(false);
        }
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
                self.patch_open_settings_tabs(serde_json::json!({
                    "startup_behavior": behavior,
                }));
            }
            InternalPageMessage::SetNewTabBehavior { behavior } => {
                self.settings.new_tab_behavior = behavior;
                self.save_settings_if_normal();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "new_tab_behavior": behavior,
                }));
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
                    self.settings.homepage_url = clean_url.clone();
                    self.save_settings_if_normal();
                    self.patch_open_settings_tabs(serde_json::json!({
                        "homepage_url": clean_url,
                        "status_message": "Anasayfa adresi kaydedildi.",
                    }));
                } else {
                    let restored = self.settings.homepage_url.clone();
                    self.patch_open_settings_tabs(serde_json::json!({
                        "homepage_url": restored,
                        "status_message": "Geçersiz anasayfa adresi (http://, https://, about:blank veya anvil:// kullanın).",
                    }));
                }
            }
            InternalPageMessage::SetSearchEngine { engine } => {
                self.settings.search_engine = engine;
                self.settings.custom_search_url = None;
                self.save_settings_if_normal();
                self.refresh_open_internal_tabs(Some(HOME_PAGE_URL));
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "search_engine": engine,
                    "custom_search_url": "",
                }));
            }
            InternalPageMessage::SetCustomSearchUrl { url } => {
                self.settings.custom_search_url = url.clone();
                self.save_settings_if_normal();
                self.refresh_open_internal_tabs(Some(HOME_PAGE_URL));
                self.patch_open_settings_tabs(serde_json::json!({
                    "custom_search_url": url,
                    "status_message": "Özel arama motoru güncellendi.",
                }));
            }
            InternalPageMessage::SetTabBarPosition { position } => {
                self.handle_popup_action(PopupAction::SetTabBarPosition(position));
            }
            InternalPageMessage::SetSidebarExpanded { expanded } => {
                self.handle_popup_action(PopupAction::SetSidebarExpanded(expanded));
            }
            InternalPageMessage::SetAnimationSpeed { speed } => {
                self.set_animation_speed(speed);
            }
            InternalPageMessage::SetDefaultZoomPercent { percent } => {
                self.handle_popup_action(PopupAction::SetDefaultZoomPercent(percent));
            }
            InternalPageMessage::SetAutoSleepMinutes { minutes } => {
                self.settings.auto_sleep_minutes = minutes;
                self.save_settings_if_normal();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "auto_sleep_minutes": minutes,
                }));
            }
            InternalPageMessage::SetWorkspaceGraceSeconds { seconds } => {
                self.settings.workspace_grace_seconds = seconds;
                self.save_settings_if_normal();
                self.refresh_settings_popover();
                self.patch_open_settings_tabs(serde_json::json!({
                    "workspace_grace_seconds": seconds,
                }));
            }
            InternalPageMessage::AddNeverSleepDomain { domain } => {
                if !self.is_private && !domain.is_empty() {
                    self.settings.never_sleep_domains.insert(domain);
                    self.save_settings_if_normal();
                }
                self.refresh_settings_popover();
                let domains: Vec<String> = self.settings.never_sleep_domains.iter().cloned().collect();
                self.patch_open_settings_tabs(serde_json::json!({
                    "never_sleep_domains": domains,
                }));
            }
            InternalPageMessage::RemoveNeverSleepDomain { domain } => {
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
                    "show_bookmarks_bar" => {
                        if !self.is_private {
                            self.settings.show_bookmarks_bar = value;
                            self.reload_bookmark_bar_entries();
                        }
                    }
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
                self.refresh_settings_popover();
                let effective_value = match key.as_str() {
                    "show_bookmarks_bar" => !self.is_private && self.settings.show_bookmarks_bar,
                    _ => value,
                };
                self.patch_open_settings_tabs(serde_json::json!({
                    "toggles": { key: effective_value },
                }));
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
                        self.last_preview_capture.remove(&tid);
                        self.pending_nav_dir.remove(&tid);
                        self.download_rows.retain(|_, track| track.tab_id != tid);
                        if let Some(path) = preview_path {
                            let _ = std::fs::remove_file(path);
                        }
                    }
                    self.session_dirty = true;
                    self.clear_pending_permissions_for_tabs(&deleted_tab_ids);
                    self.sync_after_workspace_change();
                    if interrupted_any {
                        self.refresh_downloads_popover_if_open();
                        self.refresh_open_internal_tabs(Some(DOWNLOADS_PAGE_URL));
                    }
                }
                self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            }
            InternalPageMessage::RefreshAdblockLists => self.start_adblock_refresh_background(),
            InternalPageMessage::SetCustomAdblockRules { rules } => {
                self.settings.custom_adblock_rules = rules.clone();
                // F2: Compile custom rules off-lock and swap the Arc pointer in ~10ns.
                let current = self.adblock_shared.read().ok().map(|g| Arc::clone(&g));
                if let Some(cur) = current {
                    let updated = Arc::new(cur.with_custom_rules(&rules));
                    if let Ok(mut guard) = self.adblock_shared.write() {
                        *guard = updated;
                    }
                }
                self.webview.sync_adblock_scripts();
                self.save_settings_if_normal();
                self.patch_open_settings_tabs(serde_json::json!({
                    "status_message": "Özel Adblock kuralları kaydedildi.",
                }));
            }
            InternalPageMessage::RemoveAdblockPausedDomain { domain } => {
                self.handle_popup_action(PopupAction::RemoveAdblockPausedDomain(domain));
            }
            InternalPageMessage::SetSitePermission {
                origin,
                permission,
                allowed,
            } => {
                if !self.is_private {
                    self.settings
                        .site_permissions
                        .entry(origin.clone())
                        .or_default()
                        .insert(permission.clone(), allowed);
                    self.webview.set_site_permission(&origin, &permission, Some(allowed));
                    self.webview
                        .set_profile_permission_state(&origin, &permission, allowed);
                    self.save_settings_if_normal();
                    let patch = self.build_site_permissions_patch_json();
                    self.patch_open_settings_tabs(patch);
                }
            }
            InternalPageMessage::ResetSitePermission { origin, permission } => {
                if !self.is_private {
                    if let Some(map) = self.settings.site_permissions.get_mut(&origin) {
                        map.remove(&permission);
                        if map.is_empty() {
                            self.settings.site_permissions.remove(&origin);
                        }
                    }
                    self.seen_permissions
                        .remove(&(origin.clone(), permission.clone()));
                    self.webview.set_site_permission(&origin, &permission, None);
                    self.webview.reset_profile_permission(&origin, &permission);
                    self.save_settings_if_normal();
                    let patch = self.build_site_permissions_patch_json();
                    self.patch_open_settings_tabs(patch);
                }
            }
            InternalPageMessage::OpenDefaultAppsSettings => {
                self.deferred_ops.push(DeferredWinOp::OpenDefaultAppsSettings);
            }
            InternalPageMessage::ImportChromeAll { profile_id } => {
                self.start_chrome_all_import_background(profile_id);
            }
            InternalPageMessage::RefreshChromeProfiles => {
                self.trigger_chrome_profile_scan_if_needed(true);
            }
            InternalPageMessage::ImportChromeBookmarksAuto { profile_id } => {
                self.start_chrome_bookmarks_auto_import_background(profile_id);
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
            }
            InternalPageMessage::CheckForUpdates => self.start_update_check(false),
            InternalPageMessage::InstallUpdate => self.start_update_install(),
            InternalPageMessage::RestartBrowser => self.restart_browser_after_update(),
            InternalPageMessage::CancelUpdateDownload => {
                self.update_cancel.store(true, Ordering::Release);
            }
            InternalPageMessage::SearchPasswords { query } => {
                self.password_search_query = query;
                self.push_passwords_patch(tab_id);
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
                    let (msg, is_err) = if let Some(ref db) = self.db {
                        match db.upsert_single_password(
                            &site_name,
                            &url,
                            &username,
                            &password,
                            &note,
                            now_ms as i64,
                        ) {
                            Ok(_) => ("Şifre kaydedildi.".to_string(), false),
                            Err(err) => (format!("Kaydetme hatası: {err}"), true),
                        }
                    } else {
                        ("Veritabanı kullanılamıyor.".to_string(), true)
                    };
                    zeroize_string(&mut password);
                    self.internal_status_msgs
                        .insert(PASSWORDS_PAGE_URL, msg.clone());
                    self.refresh_password_match_cache();
                    self.patch_open_passwords_tabs(Some((&msg, is_err)));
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
                    let (msg, is_err) = if let Some(ref db) = self.db {
                        match db.update_password_by_id(
                            id,
                            &site_name,
                            &url,
                            &username,
                            password.as_deref(),
                            &note,
                            now_ms as i64,
                        ) {
                            Ok(true) => ("Şifre güncellendi.".to_string(), false),
                            Ok(false) => ("Güncellenecek şifre bulunamadı.".to_string(), true),
                            Err(err) => (format!("Güncelleme hatası: {err}"), true),
                        }
                    } else {
                        ("Veritabanı kullanılamıyor.".to_string(), true)
                    };
                    if let Some(ref mut p) = password {
                        zeroize_string(p);
                    }
                    self.internal_status_msgs
                        .insert(PASSWORDS_PAGE_URL, msg.clone());
                    self.refresh_password_match_cache();
                    self.patch_open_passwords_tabs(Some((&msg, is_err)));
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
                    let (msg, is_err, deleted) = if let Some(ref db) = self.db {
                        match db.delete_password(id) {
                            Ok(true) => ("Şifre silindi.".to_string(), false, true),
                            Ok(false) => ("Silinecek şifre bulunamadı.".to_string(), true, false),
                            Err(err) => (format!("Silme hatası: {err}"), true, false),
                        }
                    } else {
                        ("Veritabanı kullanılamıyor.".to_string(), true, false)
                    };
                    self.internal_status_msgs
                        .insert(PASSWORDS_PAGE_URL, msg.clone());
                    self.refresh_password_match_cache();
                    if deleted {
                        self.remove_password_row_in_open_tabs(id, Some((&msg, is_err)));
                    } else {
                        self.patch_open_passwords_tabs(Some((&msg, is_err)));
                    }
                }
            }
            InternalPageMessage::OpenPasswordSite { url } => {
                if let Some(valid_url) = crate::home_page::validate_http_url(&url) {
                    self.open_new_tab(valid_url);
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
            InternalPageMessage::SearchHistory { query } => {
                self.push_history_patch(tab_id, &query);
            }
            InternalPageMessage::DeleteHistoryItem { url, id } => {
                if !self.is_private {
                    if let Some(ref db) = self.db {
                        let _ = db.delete_history_entry(&url);
                    }
                    self.remove_history_row_in_open_tabs(id, &url);
                }
            }
            InternalPageMessage::ClearBrowsingData {
                history,
                cookies,
                cache,
                range_hours,
            } => {
                if history && !self.is_private {
                    if let Some(ref db) = self.db {
                        if let Some(hours) = range_hours {
                            let cutoff_ms = (now_ms as i64)
                                .saturating_sub((hours as i64).saturating_mul(3_600_000));
                            let _ = db.clear_history_since(cutoff_ms);
                        } else {
                            let _ = db.clear_history();
                        }
                    }
                }
                if cache && !self.is_private {
                    self.clear_disk_caches_best_effort();
                    self.home_favicon_cache.borrow_mut().clear();
                }
                if let Some(hours) = range_hours {
                    let end_secs = (now_ms as f64) / 1000.0;
                    let start_secs = (end_secs - (hours as f64) * 3600.0).max(0.0);
                    self.webview.clear_browsing_data_in_time_range(
                        cookies,
                        cache,
                        history,
                        start_secs,
                        end_secs,
                    );
                } else {
                    self.webview.clear_browsing_data(cookies, cache, history);
                }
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
