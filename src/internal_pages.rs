use std::fmt::Write as _;

use serde::Deserialize;

use crate::config::{
    AnimationSpeed, GpuAccelerationMode, NewTabBehavior, SearchEngine, Settings, StartupBehavior,
    TabBarPosition, DOWNLOADS_PAGE_URL, HISTORY_PAGE_URL, HOME_PAGE_URL, PASSWORDS_PAGE_URL,
    SETTINGS_PAGE_URL,
};
use crate::home_page::{
    build_page_body_class, color_to_css, escape_html, render_internal_theme_signature_css,
    theme_base_bg_hex, theme_danger_colors, validate_http_url,
};
use crate::theme::{themes_in_family, ThemeFamily, ThemeId, ThemeTokens};

const MAX_INTERNAL_MESSAGE_BYTES: usize = 256 * 1024;
const MAX_FIELD_CHARS: usize = 2048;
const MAX_ADBLOCK_RULES: usize = 2000;
const MAX_ADBLOCK_RULE_CHARS: usize = 512;

pub const INTERNAL_PAGE_CSP: &str =
    "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:; form-action 'none'; base-uri 'none';";

const ALLOWED_TOGGLE_KEYS: [&str; 15] = [
    "hover_preview_enabled",
    "show_home_button",
    "show_bookmarks_bar",
    "show_ram_pill",
    "show_workspaces",
    "game_flow_mode",
    "adblock_enabled",
    "password_autosave_enabled",
    "general_autofill_enabled",
    "clear_history_on_exit",
    "confirm_close_multiple_tabs",
    "auto_check_updates",
    "ctrl_tab_mru",
    "sidebar_hover_expand",
    "omnibox_search_suggestions",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceSummary {
    pub id: u64,
    pub name: String,
    pub badge: String,
    pub tab_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SitePermissionEntry {
    pub origin: String,
    pub permission: String,
    pub allowed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpdateBannerState {
    pub status_text: String,
    pub available_version: Option<String>,
    pub missing_sha256: bool,
    pub release_notes: Option<String>,
    pub download_percent: Option<u8>,
    pub busy: bool,
    pub restart_ready: bool,
    pub integrity_note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromeProfileOption {
    pub id: String,
    pub label: String,
}

pub struct SettingsPageData<'a> {
    pub theme: &'a ThemeTokens,
    pub settings: &'a Settings,
    pub workspaces: &'a [WorkspaceSummary],
    pub site_permissions: &'a [SitePermissionEntry],
    pub adblock_refresh_status: Option<&'a str>,
    pub adblock_refreshing: bool,
    pub update: UpdateBannerState,
    pub is_private: bool,
    pub chrome_all_importing: bool,
    pub chrome_profiles_loading: bool,
    pub chrome_profiles: &'a [ChromeProfileOption],
    pub is_default_browser: bool,
    pub status_message: Option<&'a str>,
}

/// Public view model for `anvil://passwords`.
///
/// Security invariant: plaintext passwords must never be placed in this struct
/// or embedded inside rendered HTML. Use `RevealPassword` / `window.__anvilRevealPassword`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasswordPageEntry {
    pub id: i64,
    pub site_name: String,
    pub host: String,
    pub url: String,
    pub username: String,
    pub note: String,
}

pub struct PasswordsPageData<'a> {
    pub theme: &'a ThemeTokens,
    pub entries: &'a [PasswordPageEntry],
    pub total_count: usize,
    pub search_query: &'a str,
    pub is_private: bool,
    pub chrome_all_importing: bool,
    pub status_message: Option<&'a str>,
    pub animation_speed: AnimationSpeed,
    pub game_mode: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryPageEntry {
    pub id: i64,
    pub url: String,
    pub title: String,
    pub domain: String,
    pub visit_count: i64,
    pub last_visited_ms: i64,
    pub last_visited_label: String,
}

/// Classifies a Unix epoch millisecond timestamp against local calendar midnight (`today_start_ms`)
/// into sticky history sections: `"Bugün"`, `"Dün"`, `"Son 7 Gün"`, or `"Daha Eski"`.
pub fn classify_history_date_group(ts_ms: i64, today_start_ms: i64) -> &'static str {
    const DAY_MS: i64 = 86_400_000;
    if ts_ms >= today_start_ms {
        "Bugün"
    } else if ts_ms >= today_start_ms.saturating_sub(DAY_MS) {
        "Dün"
    } else if ts_ms >= today_start_ms.saturating_sub(7 * DAY_MS) {
        "Son 7 Gün"
    } else {
        "Daha Eski"
    }
}

/// Returns local calendar midnight (00:00:00.000) in Unix epoch milliseconds.
pub fn local_today_start_epoch_ms() -> i64 {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    #[cfg(windows)]
    {
        #[repr(C)]
        struct SystemTimeWin {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetLocalTime(lp_system_time: *mut SystemTimeWin);
        }
        let mut st = SystemTimeWin {
            year: 0,
            month: 0,
            day_of_week: 0,
            day: 0,
            hour: 0,
            minute: 0,
            second: 0,
            milliseconds: 0,
        };
        unsafe {
            GetLocalTime(&mut st);
        }
        let since_midnight_ms = ((st.hour as i64) * 3600
            + (st.minute as i64) * 60
            + (st.second as i64))
            * 1000
            + (st.milliseconds as i64);
        now_ms.saturating_sub(since_midnight_ms)
    }
    #[cfg(not(windows))]
    {
        const DAY_MS: i64 = 86_400_000;
        now_ms - (now_ms % DAY_MS)
    }
}

pub struct HistoryPageData<'a> {
    pub theme: &'a ThemeTokens,
    pub entries: &'a [HistoryPageEntry],
    pub is_private: bool,
    pub status_message: Option<&'a str>,
    pub animation_speed: AnimationSpeed,
    pub game_mode: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadPageEntry {
    pub id: i64,
    pub url: String,
    pub filename: String,
    pub dest_path: String,
    pub status: String,
    pub progress_percent: Option<u8>,
    pub bytes_received: u64,
    pub total_bytes: Option<u64>,
    pub created_label: String,
}

pub struct DownloadsPageData<'a> {
    pub theme: &'a ThemeTokens,
    pub entries: &'a [DownloadPageEntry],
    pub is_private: bool,
    pub status_message: Option<&'a str>,
    pub animation_speed: AnimationSpeed,
    pub game_mode: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InternalPageMessage {
    Navigate {
        url: String,
    },
    OpenNewTab {
        url: String,
    },
    SetTheme {
        theme_id: ThemeId,
    },
    SetStartupBehavior {
        behavior: StartupBehavior,
    },
    SetNewTabBehavior {
        behavior: NewTabBehavior,
    },
    SetHomepage {
        url: String,
    },
    SetSearchEngine {
        engine: SearchEngine,
    },
    SetCustomSearchUrl {
        url: Option<String>,
    },
    SetTabBarPosition {
        position: TabBarPosition,
    },
    SetSidebarExpanded {
        expanded: bool,
    },
    SetAnimationSpeed {
        speed: AnimationSpeed,
    },
    SetGpuAcceleration {
        mode: GpuAccelerationMode,
    },
    SetDefaultZoomPercent {
        percent: u16,
    },
    SetAutoSleepMinutes {
        minutes: u32,
    },
    SetWorkspaceGraceSeconds {
        seconds: u32,
    },
    AddNeverSleepDomain {
        domain: String,
    },
    RemoveNeverSleepDomain {
        domain: String,
    },
    SetToggle {
        key: String,
        value: bool,
    },
    AddWorkspace {
        name: String,
    },
    RenameWorkspace {
        id: u64,
        name: String,
    },
    DeleteWorkspace {
        id: u64,
    },
    RefreshAdblockLists,
    SetCustomAdblockRules {
        rules: Vec<String>,
    },
    RemoveAdblockPausedDomain {
        domain: String,
    },
    SetSitePermission {
        origin: String,
        permission: String,
        allowed: bool,
    },
    ResetSitePermission {
        origin: String,
        permission: String,
    },
    OpenDefaultAppsSettings,
    ImportChromeAll {
        #[serde(default)]
        profile_id: Option<String>,
    },
    ImportChromeBookmarksAuto {
        #[serde(default)]
        profile_id: Option<String>,
    },
    RefreshChromeProfiles,
    ImportChromeBookmarksHtml,
    ExportBookmarksHtml,
    PickDownloadDir,
    ResetDownloadDir,
    CheckForUpdates,
    InstallUpdate,
    OpenReleasePage,
    RestartBrowser,
    CancelUpdateDownload,
    SearchPasswords {
        query: String,
    },
    AddPassword {
        site_name: String,
        url: String,
        username: String,
        password: String,
        note: String,
    },
    UpdatePassword {
        id: i64,
        site_name: String,
        url: String,
        username: String,
        password: Option<String>,
        note: String,
    },
    RevealPassword {
        id: i64,
    },
    CopyPassword {
        id: i64,
    },
    DeletePassword {
        id: i64,
    },
    OpenPasswordSite {
        url: String,
    },
    ImportPasswordsCsv,
    ExportPasswordsCsv,
    ClearAllPasswords,
    SearchHistory {
        query: String,
    },
    DeleteHistoryItem {
        url: String,
        #[serde(default)]
        id: Option<i64>,
    },
    DeleteHistoryDomain {
        domain: String,
        #[serde(default)]
        query: String,
    },
    ClearBrowsingData {
        history: bool,
        cookies: bool,
        cache: bool,
        #[serde(default)]
        range_hours: Option<u64>,
    },
    PauseDownload {
        id: i64,
    },
    ResumeDownload {
        id: i64,
    },
    CancelDownload {
        id: i64,
    },
    OpenDownload {
        id: i64,
    },
    RevealDownload {
        id: i64,
    },
    DeleteDownload {
        id: i64,
    },
    ClearDownloads,
    ReloadTab,
    GoHome,
}

fn is_allowed_site_permission_key(key: &str) -> bool {
    matches!(
        key,
        "microphone"
            | "camera"
            | "geolocation"
            | "notifications"
            | "clipboard_read"
            | "clipboard"
            | "autoplay"
            | "media_autoplay"
            | "auto_play"
            | "midi"
            | "sensors"
            | "other_sensors"
            | "file_read_write"
            | "local_fonts"
            | "window_management"
            | "multiple_automatic_downloads"
    )
}

pub fn parse_internal_message(raw_json: &str) -> Option<InternalPageMessage> {
    if raw_json.len() > MAX_INTERNAL_MESSAGE_BYTES {
        return None;
    }
    let msg: InternalPageMessage = serde_json::from_str(raw_json).ok()?;
    match msg {
        InternalPageMessage::Navigate { url } => {
            Some(InternalPageMessage::Navigate {
                url: validate_nav_url(&url)?,
            })
        }
        InternalPageMessage::OpenNewTab { url } => {
            Some(InternalPageMessage::OpenNewTab {
                url: validate_nav_url(&url)?,
            })
        }
        InternalPageMessage::SetAutoSleepMinutes { minutes } => {
            (minutes <= 1440).then_some(InternalPageMessage::SetAutoSleepMinutes { minutes })
        }
        InternalPageMessage::SetWorkspaceGraceSeconds { seconds } => {
            (seconds <= 3600).then_some(InternalPageMessage::SetWorkspaceGraceSeconds { seconds })
        }
        InternalPageMessage::AddNeverSleepDomain { domain } => {
            let domain = normalize_domain_input(&domain)?;
            Some(InternalPageMessage::AddNeverSleepDomain { domain })
        }
        InternalPageMessage::RemoveNeverSleepDomain { domain } => {
            let domain = clean_short_text(&domain, 255)?;
            Some(InternalPageMessage::RemoveNeverSleepDomain { domain })
        }
        InternalPageMessage::SearchPasswords { query } => {
            let trimmed = query.trim();
            if trimmed.chars().any(|c| c == '\0' || c.is_control()) {
                return None;
            }
            Some(InternalPageMessage::SearchPasswords {
                query: trimmed.chars().take(256).collect(),
            })
        }
        InternalPageMessage::SetHomepage { url } => {
            Some(InternalPageMessage::SetHomepage {
                url: validate_nav_url(&url)?,
            })
        }
        InternalPageMessage::SetCustomSearchUrl { url } => match url {
            None => Some(InternalPageMessage::SetCustomSearchUrl { url: None }),
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    Some(InternalPageMessage::SetCustomSearchUrl { url: None })
                } else if trimmed.contains("{query}") {
                    let probe = trimmed.replace("{query}", "test");
                    validate_http_url(&probe)?;
                    Some(InternalPageMessage::SetCustomSearchUrl {
                        url: Some(trimmed.chars().take(MAX_FIELD_CHARS).collect()),
                    })
                } else {
                    None
                }
            }
        },
        InternalPageMessage::SetDefaultZoomPercent { percent } => {
            if (50..=200).contains(&percent) {
                Some(InternalPageMessage::SetDefaultZoomPercent { percent })
            } else {
                None
            }
        }
        InternalPageMessage::SetToggle { key, value } => {
            if ALLOWED_TOGGLE_KEYS.contains(&key.as_str()) {
                Some(InternalPageMessage::SetToggle { key, value })
            } else {
                None
            }
        }
        InternalPageMessage::AddWorkspace { name } => {
            let name = clean_short_text(&name, 48)?;
            Some(InternalPageMessage::AddWorkspace { name })
        }
        InternalPageMessage::RenameWorkspace { id, name } => {
            let name = clean_short_text(&name, 48)?;
            Some(InternalPageMessage::RenameWorkspace { id, name })
        }
        InternalPageMessage::SetCustomAdblockRules { rules } => {
            if rules.len() > MAX_ADBLOCK_RULES {
                return None;
            }
            let cleaned: Vec<String> = rules
                .into_iter()
                .filter_map(|line| {
                    let t = line.trim();
                    if t.is_empty() || t.chars().any(|c| c == '\0' || c.is_control()) {
                        None
                    } else {
                        Some(t.chars().take(MAX_ADBLOCK_RULE_CHARS).collect())
                    }
                })
                .collect();
            Some(InternalPageMessage::SetCustomAdblockRules { rules: cleaned })
        }
        InternalPageMessage::RemoveAdblockPausedDomain { domain } => {
            let domain = clean_short_text(&domain, 255)?;
            Some(InternalPageMessage::RemoveAdblockPausedDomain { domain })
        }
        InternalPageMessage::SetSitePermission {
            origin,
            permission,
            allowed,
        } => {
            let origin = crate::platform::webview::normalize_permission_origin(&origin)?;
            let perm_key = clean_short_text(&permission, 64)?.to_ascii_lowercase();
            if !is_allowed_site_permission_key(&perm_key) {
                return None;
            }
            Some(InternalPageMessage::SetSitePermission {
                origin,
                permission: perm_key,
                allowed,
            })
        }
        InternalPageMessage::ResetSitePermission { origin, permission } => {
            let origin = clean_short_text(&origin, 512)?;
            let permission = clean_short_text(&permission, 64)?;
            Some(InternalPageMessage::ResetSitePermission { origin, permission })
        }
        InternalPageMessage::ImportChromeAll { profile_id } => {
            let cleaned = validate_profile_id(profile_id)?;
            Some(InternalPageMessage::ImportChromeAll {
                profile_id: cleaned,
            })
        }
        InternalPageMessage::ImportChromeBookmarksAuto { profile_id } => {
            let cleaned = validate_profile_id(profile_id)?;
            Some(InternalPageMessage::ImportChromeBookmarksAuto {
                profile_id: cleaned,
            })
        }
        InternalPageMessage::AddPassword {
            site_name,
            url,
            username,
            password,
            note,
        } => {
            let url = validate_http_url(&url)?;
            let site_name = clean_short_text(&site_name, 128).unwrap_or_else(|| {
                url::Url::parse(&url)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_string))
                    .unwrap_or_else(|| url.clone())
            });
            let username = clean_short_text(&username, 256).unwrap_or_default();
            if password.is_empty() || password.chars().count() > 1024 || password.contains('\0') {
                return None;
            }
            let note = clean_multiline_text(&note, 1024);
            Some(InternalPageMessage::AddPassword {
                site_name,
                url,
                username,
                password,
                note,
            })
        }
        InternalPageMessage::UpdatePassword {
            id,
            site_name,
            url,
            username,
            password,
            note,
        } => {
            if id <= 0 {
                return None;
            }
            let url = validate_http_url(&url)?;
            let site_name = clean_short_text(&site_name, 128).unwrap_or_else(|| url.clone());
            let username = clean_short_text(&username, 256).unwrap_or_default();
            let password = match password {
                Some(p) if p.is_empty() => None,
                Some(p) if p.chars().count() <= 1024 && !p.contains('\0') => Some(p),
                Some(_) => return None,
                None => None,
            };
            let note = clean_multiline_text(&note, 1024);
            Some(InternalPageMessage::UpdatePassword {
                id,
                site_name,
                url,
                username,
                password,
                note,
            })
        }
        InternalPageMessage::RevealPassword { id }
        | InternalPageMessage::CopyPassword { id }
        | InternalPageMessage::DeletePassword { id } => {
            if id > 0 {
                Some(match msg {
                    InternalPageMessage::RevealPassword { .. } => {
                        InternalPageMessage::RevealPassword { id }
                    }
                    InternalPageMessage::CopyPassword { .. } => {
                        InternalPageMessage::CopyPassword { id }
                    }
                    _ => InternalPageMessage::DeletePassword { id },
                })
            } else {
                None
            }
        }
        InternalPageMessage::OpenPasswordSite { url } => {
            Some(InternalPageMessage::OpenPasswordSite {
                url: validate_http_url(&url)?,
            })
        }
        InternalPageMessage::SearchHistory { query } => {
            let trimmed = query.trim();
            if trimmed.chars().any(|c| c == '\0' || c.is_control()) {
                return None;
            }
            Some(InternalPageMessage::SearchHistory {
                query: trimmed.chars().take(256).collect(),
            })
        }
        InternalPageMessage::DeleteHistoryItem { url, id } => {
            let url = validate_nav_url(&url)?;
            Some(InternalPageMessage::DeleteHistoryItem {
                url,
                id: id.filter(|&v| v > 0),
            })
        }
        InternalPageMessage::DeleteHistoryDomain { domain, query } => {
            let domain = clean_short_text(&domain, 255)?;
            let query_trimmed = query.trim();
            if query_trimmed.chars().any(|c| c == '\0' || c.is_control()) {
                return None;
            }
            Some(InternalPageMessage::DeleteHistoryDomain {
                domain,
                query: query_trimmed.chars().take(256).collect(),
            })
        }
        InternalPageMessage::ClearBrowsingData {
            history,
            cookies,
            cache,
            range_hours,
        } => {
            let valid_range = range_hours.is_none_or(|h| h > 0 && h <= 87_600);
            if (history || cookies || cache) && valid_range {
                Some(InternalPageMessage::ClearBrowsingData {
                    history,
                    cookies,
                    cache,
                    range_hours,
                })
            } else {
                None
            }
        }
        InternalPageMessage::PauseDownload { id }
        | InternalPageMessage::ResumeDownload { id }
        | InternalPageMessage::CancelDownload { id }
        | InternalPageMessage::OpenDownload { id }
        | InternalPageMessage::RevealDownload { id }
        | InternalPageMessage::DeleteDownload { id } => {
            if id > 0 {
                Some(msg)
            } else {
                None
            }
        }
        other => Some(other),
    }
}

pub fn render_settings_html(data: &SettingsPageData<'_>) -> String {
    let theme = data.theme;
    let s = data.settings;
    let mut html = String::with_capacity(28 * 1024);
    write_page_head(
        &mut html,
        "AnvilBrowser — Ayarlar",
        theme,
        s.animation_speed,
        s.game_flow_mode,
        SETTINGS_CSS,
    );

    let esc_home = escape_html(&s.homepage_url);
    let esc_custom_search = escape_html(s.custom_search_url.as_deref().unwrap_or(""));
    let esc_dl_dir = escape_html(
        s.download_dir
            .as_deref()
            .filter(|d| !d.trim().is_empty())
            .unwrap_or("Varsayılan (İndirilenler)"),
    );
    let custom_rules_text = escape_html(&s.custom_adblock_rules.join("\n"));

    html.push_str(
        r##"<div class="shell">
  <aside class="nav">
    <div class="nav-brand">
      <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9c.2.6.8 1 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>
      <span>Ayarlar</span>
    </div>
    <input class="search-box" id="settingsSearch" type="search" placeholder="Ayarlarda ara...">
    <nav class="nav-links" id="navLinks">
      <a href="#genel" class="nav-item active" data-sec="genel">Genel</a>
      <a href="#gorunum" class="nav-item" data-sec="gorunum">Görünüm &amp; Temalar</a>
      <a href="#performans" class="nav-item" data-sec="performans">Performans &amp; Uyku</a>
      <a href="#calisma" class="nav-item" data-sec="calisma">Çalışma Alanları</a>
      <a href="#kalkan" class="nav-item" data-sec="kalkan">Kalkan &amp; İzinler</a>
      <a href="#veri" class="nav-item" data-sec="veri">İçe / Dışa Aktar</a>
      <a href="#gizlilik" class="nav-item" data-sec="gizlilik">Gizlilik &amp; Güncelleme</a>
      <a href="#kisayollar" class="nav-item" data-sec="kisayollar">Kısayollar</a>
    </nav>
    <div class="nav-footer">
"##,
    );
    let _ = write!(
        html,
        r#"      <button type="button" class="nav-link-btn" data-nav="{HOME_PAGE_URL}">Anasayfa</button>
      <button type="button" class="nav-link-btn" data-nav="{PASSWORDS_PAGE_URL}">Şifre Kasası</button>
      <button type="button" class="nav-link-btn" data-nav="{HISTORY_PAGE_URL}">Geçmiş</button>
      <button type="button" class="nav-link-btn" data-nav="{DOWNLOADS_PAGE_URL}">İndirmeler</button>
    </div>
  </aside>
  <main class="content" id="settingsMain">
"#
    );
    if data.is_private {
        html.push_str(
            r#"    <div class="status-banner private-banner">Gizli pencerede kalıcı veri kaydı ve içe aktarma devre dışıdır.</div>
"#,
        );
    }
    if let Some(msg) = data.status_message.filter(|m| !m.trim().is_empty()) {
        let _ = writeln!(
            html,
            r#"    <div class="status-banner" id="settingsStatusBanner">{}</div>"#,
            escape_html(msg)
        );
    } else {
        html.push_str(
            r#"    <div class="status-banner" id="settingsStatusBanner" hidden></div>
"#,
        );
    }

    // Section 1: Genel
    let default_browser_row = if data.is_default_browser {
        r#"      <div class="row" id="defaultBrowserRow">
        <div class="row-meta">
          <div class="row-title">Varsayılan Tarayıcı</div>
          <div class="row-sub"><span class="pill-badge default-ok-badge">AnvilBrowser şu anda varsayılan tarayıcınız</span></div>
        </div>
        <button type="button" class="btn" id="openDefaultAppsBtn">Windows Ayarlarını Aç</button>
      </div>"#
    } else {
        r#"      <div class="row" id="defaultBrowserRow">
        <div class="row-meta">
          <div class="row-title">Varsayılan Tarayıcı</div>
          <div class="row-sub">AnvilBrowser varsayılan tarayıcınız değil</div>
        </div>
        <button type="button" class="btn btn-primary" id="openDefaultAppsBtn">Varsayılan Tarayıcı Yap</button>
      </div>"#
    };
    let _ = write!(
        html,
        r#"    <section class="panel" id="genel" data-search="genel varsayilan tarayici default browser baslangic yeni sekme anasayfa arama motoru custom search homepage startup">
      <h2>Genel</h2>
{default_browser_row}
      <div class="row">
        <div class="row-meta">
          <div class="row-title">Başlangıç Davranışı</div>
          <div class="row-sub">Tarayıcı açıldığında hangi sayfalarla başlansın</div>
        </div>
        <div class="seg">
"#
    );
    for (beh, label) in [
        (StartupBehavior::RestoreSession, "Son Oturum"),
        (StartupBehavior::OpenHomepage, "Anasayfa"),
        (StartupBehavior::OpenNewTab, "Yeni Sekme"),
    ] {
        let val = serde_enum_str(&beh);
        let active = if s.startup_behavior == beh { " active" } else { "" };
        let _ = writeln!(
            html,
            r#"          <button type="button" class="seg-btn{active}" data-startup="{val}">{label}</button>"#
        );
    }
    html.push_str(
        r#"        </div>
      </div>
      <div class="row">
        <div class="row-meta">
          <div class="row-title">Yeni Sekme Davranışı</div>
          <div class="row-sub">Yeni sekme açıldığında yüklenecek varsayılan sayfa</div>
        </div>
        <div class="seg">
"#,
    );
    for (beh, label) in [
        (NewTabBehavior::AnvilHome, "Anvil Anasayfa"),
        (NewTabBehavior::SameAsHomepage, "Anasayfa ile Aynı"),
        (NewTabBehavior::Google, "Google"),
        (NewTabBehavior::Blank, "Boş Sayfa"),
    ] {
        let val = serde_enum_str(&beh);
        let active = if s.new_tab_behavior == beh { " active" } else { "" };
        let _ = writeln!(
            html,
            r#"          <button type="button" class="seg-btn{active}" data-newtab="{val}">{label}</button>"#
        );
    }
    let _ = write!(
        html,
        r#"        </div>
      </div>
      <div class="row">
        <div class="row-meta">
          <div class="row-title">Özel Anasayfa URL</div>
          <div class="row-sub">Yeni pencere veya Ana Sayfa düğmesi açıldığında gidilecek adres</div>
        </div>
        <div class="stack-end">
          <div class="row-inline">
            <input id="homepageInput" class="inp" type="text" value="{esc_home}" placeholder="anvil://home">
            <button type="button" class="btn btn-primary" id="saveHomepageBtn">Kaydet</button>
          </div>
          <div class="form-err" id="homepageErr" hidden></div>
        </div>
      </div>
      <div class="row">
        <div class="row-meta">
          <div class="row-title">Arama Motoru</div>
          <div class="row-sub">Adres çubuğu ve yeni sekme aramalarında kullanılır</div>
        </div>
        <select id="engineSelect" class="inp inp-sm">"#
    );
    for (eng, label) in [
        (SearchEngine::Google, "Google"),
        (SearchEngine::DuckDuckGo, "DuckDuckGo"),
        (SearchEngine::Brave, "Brave"),
        (SearchEngine::Bing, "Bing"),
    ] {
        let val = serde_enum_str(&eng);
        let sel = if s.search_engine == eng { " selected" } else { "" };
        let _ = write!(html, r#"<option value="{val}"{sel}>{label}</option>"#);
    }
    let _ = write!(
        html,
        r#"</select>
      </div>
      <div class="row">
        <div class="row-meta">
          <div class="row-title">Özel Arama Motoru URL</div>
          <div class="row-sub">Sorgu konumu için <code>{{query}}</code> kullanın (boş bırakırsanız varsayılan motor kullanılır)</div>
        </div>
        <div class="stack-end">
          <div class="row-inline">
            <input id="customSearchInput" class="inp" type="text" value="{esc_custom_search}" placeholder="https://example.com/search?q={{query}}">
            <button type="button" class="btn btn-primary" id="saveCustomSearchBtn">Kaydet</button>
          </div>
          <div class="form-err" id="customSearchErr" hidden></div>
        </div>
      </div>
"#,
    );
    write_toggle_row(
        &mut html,
        "ctrl_tab_mru",
        "Ctrl+Tab Son Kullanılan Sekme Sırası",
        "Ctrl+Tab kısayolu ile sekmeler arasında son kullanım sırasına (MRU) göre geçiş yap",
        s.ctrl_tab_mru,
    );
    write_toggle_row(
        &mut html,
        "omnibox_search_suggestions",
        "Adres Çubuğunda Canlı Arama Önerileri",
        "Adres çubuğuna yazarken seçili arama motorundan anlık öneriler getir",
        s.omnibox_search_suggestions,
    );
    html.push_str("    </section>\n");

    // Section 2: Görünüm & 8 D1/D5 Tema
    html.push_str(
        r#"    <section class="panel" id="gorunum" data-search="gorunum tema d1 d5 swiss editorial sunset glass newsprint blueprint espresso dusk zoom sekme cubugu yer imleri cubugu bookmarks bar sol ust kenar oyun flow animasyon hizi animspeed">
      <h2>Görünüm &amp; Temalar</h2>
"#,
    );
    for family in [ThemeFamily::SwissEditorial, ThemeFamily::SunsetGlass] {
        let fam_label = escape_html(family.label());
        let _ = write!(
            html,
            r#"      <div class="theme-group">
        <div class="theme-group-title">{fam_label}</div>
        <div class="theme-grid">
"#
        );
        for t in themes_in_family(family) {
            let tid = serde_enum_str(&t.id);
            let active = if s.theme == t.id { " active" } else { "" };
            let bg = color_to_css(t.bg);
            let surf = color_to_css(t.surface);
            let acc = color_to_css(t.accent);
            let fg = color_to_css(t.fg);
            let esc_code = escape_html(t.code);
            let esc_name = escape_html(t.name);
            let mode_tag = if t.uses_mica {
                if t.is_dark { "Koyu · Cam" } else { "Açık · Cam" }
            } else if t.is_dark {
                "Koyu"
            } else {
                "Açık"
            };
            let _ = write!(
                html,
                r#"          <button type="button" class="theme-card{active}" data-theme="{tid}">
            <div class="theme-card-top"><span class="theme-code">{esc_code}</span><span class="theme-mode">{mode_tag}</span></div>
            <div class="swatches"><span style="background:{bg}"></span><span style="background:{surf}"></span><span style="background:{acc}"></span><span style="background:{fg}"></span></div>
            <div class="theme-name">{esc_name}</div>
          </button>
"#
            );
        }
        html.push_str("        </div>\n      </div>\n");
    }
    let left_sel = if s.tab_bar_position == TabBarPosition::Left {
        " active"
    } else {
        ""
    };
    let top_sel = if s.tab_bar_position == TabBarPosition::Top {
        " active"
    } else {
        ""
    };
    let sb_exp = if s.sidebar_expanded { " active" } else { "" };
    let sb_col = if !s.sidebar_expanded { " active" } else { "" };
    let _ = write!(
        html,
        r#"      <div class="row">
        <div class="row-meta"><div class="row-title">Sekme Çubuğu Konumu</div><div class="row-sub">Sol Kenar dikey sekme paneli veya klasik üst şerit</div></div>
        <div class="seg">
          <button type="button" class="seg-btn{left_sel}" data-tabpos="left">Sol Kenar</button>
          <button type="button" class="seg-btn{top_sel}" data-tabpos="top">Üst Klasik</button>
        </div>
      </div>
      <div class="row">
        <div class="row-meta"><div class="row-title">Yan Panel Modu</div><div class="row-sub">Sol kenar sekme çubuğu genişliği</div></div>
        <div class="seg">
          <button type="button" class="seg-btn{sb_exp}" data-sidebar="true">Geniş</button>
          <button type="button" class="seg-btn{sb_col}" data-sidebar="false">Dar</button>
        </div>
      </div>
      <div class="row">
        <div class="row-meta"><div class="row-title">Animasyon Hızı</div><div class="row-sub">Arayüz geçişleri, kart hareketleri ve sekme animasyonlarının temposu</div></div>
        <div class="seg">
"#,
    );
    for speed in AnimationSpeed::ALL {
        let val = serde_enum_str(&speed);
        let active = if s.animation_speed == speed {
            " active"
        } else {
            ""
        };
        let label = speed.label_tr();
        let _ = writeln!(
            html,
            r#"          <button type="button" class="seg-btn{active}" data-animspeed="{val}">{label}</button>"#
        );
    }
    let clamped_zoom = s.default_zoom_percent.clamp(50, 200);
    let _ = write!(
        html,
        r#"        </div>
      </div>
      <div class="row">
        <div class="row-meta"><div class="row-title">Varsayılan Yakınlaştırma</div><div class="row-sub">Yeni açılan sekmeler için %50 - %200 arası</div></div>
        <div class="stack-end">
          <div class="row-inline">
            <input id="zoomRange" type="range" min="50" max="200" step="5" value="{clamped_zoom}">
            <span class="mono-pill" id="zoomVal">{clamped_zoom}%</span>
          </div>
          <div class="seg" id="zoomPresets">
"#,
    );
    for pct in [75u16, 90, 100, 110, 125, 150, 175, 200] {
        let active = if clamped_zoom == pct { " active" } else { "" };
        let _ = writeln!(
            html,
            r#"            <button type="button" class="seg-btn{active}" data-zoom-preset="{pct}">{pct}%</button>"#
        );
    }
    html.push_str("          </div>\n        </div>\n      </div>\n");
    write_toggle_row(
        &mut html,
        "sidebar_hover_expand",
        "Daraltılmış Sol Çubukta Üzerine Gelince Genişle",
        "İkon rayı modunda fare sol kenar çubuğunun üzerine geldiğinde sekmeleri otomatik genişlet",
        s.sidebar_hover_expand,
    );
    write_toggle_row(
        &mut html,
        "hover_preview_enabled",
        "Sekme Üzerinde Önizleme",
        "Sekmenin üzerine gelindiğinde küçük önizleme kartı göster",
        s.hover_preview_enabled,
    );
    write_toggle_row(
        &mut html,
        "show_home_button",
        "Ana Sayfa Düğmesi",
        "Üst araç çubuğunda Ana Sayfa simgesini göster",
        s.show_home_button,
    );
    write_toggle_row_ex(
        &mut html,
        "show_bookmarks_bar",
        "Yer İmleri Çubuğu",
        if data.is_private {
            "Gizli pencerede yer işaretleri çubuğu devre dışıdır"
        } else {
            "Adres çubuğunun altında yer imleri şeridini göster (Ctrl+Shift+B)"
        },
        if data.is_private {
            false
        } else {
            s.show_bookmarks_bar
        },
        data.is_private,
    );
    write_toggle_row(
        &mut html,
        "show_ram_pill",
        "RAM Göstergesi",
        "Üst çubukta anlık bellek kullanımı rozetini göster",
        s.show_ram_pill,
    );
    write_toggle_row(
        &mut html,
        "show_workspaces",
        "Çalışma Alanları",
        "Yan panelde veya araç çubuğunda çalışma alanı düğmelerini göster",
        s.show_workspaces,
    );
    write_toggle_row(
        &mut html,
        "game_flow_mode",
        "Oyun / Flow Odak Modu",
        "Arka plan görevlerini ve görsel efektleri hafifleterek maksimum akıcılık sağlar",
        s.game_flow_mode,
    );
    html.push_str("    </section>\n");

    // Section 2b: Performans & Uyku
    let priv_dis = if data.is_private { " disabled" } else { "" };
    html.push_str(
        r#"    <section class="panel" id="performans" data-search="performans uyku ram bellek otomatik sekme calisma alani gecikme asla uyutma grafik hizlandirma webgl webgl2 gpu donanim yazilim swiftshader">
      <h2>Performans &amp; Uyku</h2>
      <div class="row">
        <div class="row-meta"><div class="row-title">Grafik Hızlandırma (WebGL 2 / GPU)</div><div class="row-sub">WebGL 2 ve 3B içerikler için GPU modu · Değişiklik tüm pencereler yeniden başlatılınca uygulanır</div></div>
        <div class="seg">
"#,
    );
    for mode in GpuAccelerationMode::ALL {
        let active = if s.gpu_acceleration == mode {
            " active"
        } else {
            ""
        };
        let key = mode.as_str();
        let label = mode.label_tr();
        let _ = writeln!(
            html,
            r#"          <button type="button" class="seg-btn{active}" data-gpumode="{key}"{priv_dis}>{label}</button>"#
        );
    }
    html.push_str(
        r#"        </div>
      </div>
      <div class="row">
        <div class="row-meta"><div class="row-title">Otomatik Sekme Uyutma</div><div class="row-sub">Arka planda bekleyen sekmeler bellekten düşürülür</div></div>
        <div class="seg">
"#,
    );
    for (mins, label) in [(2u32, "2 dk"), (5, "5 dk"), (10, "10 dk"), (30, "30 dk"), (0, "Kapalı")] {
        let active = if s.auto_sleep_minutes == mins { " active" } else { "" };
        let _ = writeln!(
            html,
            r#"          <button type="button" class="seg-btn{active}" data-autosleep="{mins}">{label}</button>"#
        );
    }
    html.push_str(
        r#"        </div>
      </div>
      <div class="row">
        <div class="row-meta"><div class="row-title">Çalışma Alanı Uyku Gecikmesi</div><div class="row-sub">Çalışma alanı değiştikten sonra sekmelerin uyutulma süresi</div></div>
        <div class="seg">
"#,
    );
    for (secs, label) in [(5u32, "5 sn"), (45, "45 sn"), (120, "2 dk"), (0, "Kapalı")] {
        let active = if s.workspace_grace_seconds == secs { " active" } else { "" };
        let _ = writeln!(
            html,
            r#"          <button type="button" class="seg-btn{active}" data-wsgrace="{secs}">{label}</button>"#
        );
    }
    let _ = write!(
        html,
        r#"        </div>
      </div>
      <div class="stack">
        <div class="row-title">Asla Uyutulmayacak Alan Adları</div>
        <div class="row-inline">
          <input id="neverSleepInput" class="inp grow" type="text" placeholder="Örn: labs.google veya *.example.com"{priv_dis}>
          <button type="button" class="btn btn-primary" id="addNeverSleepBtn"{priv_dis}>Ekle</button>
        </div>
        <div class="form-err" id="neverSleepErr" hidden></div>
        <div class="chips" id="neverSleepChips">
"#
    );
    if s.never_sleep_domains.is_empty() {
        html.push_str(r#"          <span class="muted">Korunan alan adı yok.</span>"#);
    } else {
        for dom in &s.never_sleep_domains {
            let esc_dom = escape_html(dom);
            let _ = writeln!(
                html,
                r#"          <span class="chip">{esc_dom} <button type="button" class="chip-x" data-rm-never-sleep="{esc_dom}" title="Kaldır"{priv_dis}>x</button></span>"#
            );
        }
    }
    html.push_str("        </div>\n      </div>\n    </section>\n");

    // Section 3: Çalışma Alanları
    html.push_str(
        r#"    <section class="panel" id="calisma" data-search="calisma alanlari workspace ekle yeniden adlandir sil">
      <h2>Çalışma Alanları</h2>
      <div class="row">
        <div class="row-meta"><div class="row-title">Yeni Çalışma Alanı</div><div class="row-sub">Sekmeleri proje veya bağlama göre ayırın</div></div>
        <div class="row-inline">
          <input id="newWsName" class="inp" type="text" placeholder="Örn: Araştırma">
          <button type="button" class="btn btn-primary" id="addWsBtn">Ekle</button>
        </div>
      </div>
      <div class="list" id="wsList">
"#,
    );
    let disable_ws_del = if data.workspaces.len() <= 1 { " disabled" } else { "" };
    for ws in data.workspaces {
        let esc_name = escape_html(&ws.name);
        let esc_badge = escape_html(&ws.badge);
        let _ = write!(
            html,
            r#"        <div class="list-row" data-ws-id="{id}">
          <span class="pill-badge">{esc_badge}</span>
          <input class="inp ws-name-inp" type="text" value="{esc_name}">
          <span class="muted">{tabs} sekme</span>
          <button type="button" class="btn btn-sm" data-ws-rename="{id}">Yeniden Adlandır</button>
          <button type="button" class="btn btn-sm btn-danger" data-ws-del="{id}" data-armed="0"{disable_ws_del}>Sil</button>
        </div>
"#,
            id = ws.id,
            tabs = ws.tab_count,
        );
    }
    html.push_str("      </div>\n    </section>\n");

    // Section 4: Kalkan & İzinler
    html.push_str(
        r#"    <section class="panel" id="kalkan" data-search="kalkan adblock filtre kurallar duraklatilan izinler">
      <h2>Kalkan &amp; Site İzinleri</h2>
"#,
    );
    write_toggle_row(
        &mut html,
        "adblock_enabled",
        "Reklam ve İzleyici Kalkanı (Adblock v2)",
        "Tüm sekmelerde istenmeyen reklam ve takipçileri engelle",
        s.adblock_enabled,
    );
    let refresh_label = if data.adblock_refreshing {
        "Güncelleniyor..."
    } else {
        "Listeleri Yenile"
    };
    let refresh_disabled = if data.adblock_refreshing { " disabled" } else { "" };
    let refresh_status = escape_html(data.adblock_refresh_status.unwrap_or(""));
    let _ = write!(
        html,
        r#"      <div class="row">
        <div class="row-meta"><div class="row-title">Filtre Listeleri</div><div class="row-sub" id="adblockRefreshStatus">{refresh_status}</div></div>
        <button type="button" class="btn" id="refreshAdblockBtn"{refresh_disabled}>{refresh_label}</button>
      </div>
      <div class="stack">
        <label class="row-title" for="customAdblockRules">Özel Adblock Kuralları</label>
        <textarea id="customAdblockRules" class="textarea" rows="5" placeholder="||example.com^&#10;@@||trusted.example^">{custom_rules_text}</textarea>
        <div class="end"><button type="button" class="btn btn-primary" id="saveAdblockRulesBtn">Kuralları Kaydet</button></div>
      </div>
      <div class="stack">
        <div class="row-title">Duraklatılan Alan Adları</div>
        <div class="chips" id="adblockPausedChips">
"#
    );
    if s.adblock_paused_domains.is_empty() {
        html.push_str(r#"          <span class="muted">Duraklatılan site yok.</span>"#);
    } else {
        for dom in &s.adblock_paused_domains {
            let esc_dom = escape_html(dom);
            let _ = writeln!(
                html,
                r#"          <span class="chip">{esc_dom} <button type="button" class="chip-x" data-unpause-domain="{esc_dom}" title="Kaldır">x</button></span>"#
            );
        }
    }
    html.push_str(
        r#"        </div>
      </div>
      <div class="stack">
        <div class="row-title">Site İzinleri</div>
        <div class="list" id="sitePermsList">
"#,
    );
    if data.site_permissions.is_empty() {
        html.push_str(r#"          <div class="muted">Kaydedilmiş özel site izni yok.</div>"#);
    } else {
        for perm in data.site_permissions {
            let esc_origin = escape_html(&perm.origin);
            let esc_perm = escape_html(&perm.permission);
            let perm_label = escape_html(crate::ui::popups::permission_label_tr(&perm.permission));
            let state_label = if perm.allowed { "İzin Verildi" } else { "Engellendi" };
            let allow_cls = if perm.allowed { "btn btn-sm btn-primary" } else { "btn btn-sm" };
            let block_cls = if !perm.allowed { "btn btn-sm btn-danger" } else { "btn btn-sm" };
            let _ = write!(
                html,
                r#"          <div class="list-row">
            <span class="grow"><strong>{esc_origin}</strong> <span class="muted">· {perm_label}</span></span>
            <span class="pill-badge">{state_label}</span>
            <button type="button" class="{allow_cls}" data-set-perm-origin="{esc_origin}" data-set-perm-key="{esc_perm}" data-set-perm-allow="true"{priv_dis}>İzin Ver</button>
            <button type="button" class="{block_cls}" data-set-perm-origin="{esc_origin}" data-set-perm-key="{esc_perm}" data-set-perm-allow="false"{priv_dis}>Engelle</button>
            <button type="button" class="btn btn-sm" data-reset-origin="{esc_origin}" data-reset-perm="{esc_perm}"{priv_dis}>Sıfırla</button>
          </div>
"#
            );
        }
    }
    html.push_str("        </div>\n      </div>\n    </section>\n");

    // Section 5: Chrome İçe / Dışa Aktar
    let import_all_dis = if data.is_private || data.chrome_all_importing {
        " disabled"
    } else {
        ""
    };
    let import_all_lbl = if data.chrome_all_importing {
        "Aktarılıyor..."
    } else {
        "Chrome'dan Hepsini Aktar"
    };
    let mut profile_select_html = String::new();
    if data.chrome_profiles_loading && data.chrome_profiles.is_empty() {
        profile_select_html.push_str(
            r#"<select id="chromeProfileSelect" class="sel" disabled><option value="">Profiller taranıyor...</option></select>"#,
        );
    } else if data.chrome_profiles.is_empty() {
        profile_select_html.push_str(
            r#"<select id="chromeProfileSelect" class="sel" disabled><option value="">Profil bulunamadı (HTML / CSV kullanın)</option></select>"#,
        );
    } else {
        let _ = write!(
            profile_select_html,
            r#"<select id="chromeProfileSelect" class="sel"{import_all_dis}>"#
        );
        for (idx, opt) in data.chrome_profiles.iter().enumerate() {
            let sel = if idx == 0 { " selected" } else { "" };
            let _ = write!(
                profile_select_html,
                r#"<option value="{}"{sel}>{}</option>"#,
                escape_html(&opt.id),
                escape_html(&opt.label),
            );
        }
        if data.chrome_profiles.len() > 1 {
            profile_select_html.push_str(
                r#"<option value="__all__">Tüm Profiller (Hepsini Birleştir)</option>"#,
            );
        }
        profile_select_html.push_str("</select>");
    }
    let refresh_prof_dis = if data.is_private || data.chrome_profiles_loading {
        " disabled"
    } else {
        ""
    };
    let refresh_prof_lbl = if data.chrome_profiles_loading {
        "Taranıyor..."
    } else {
        "Profilleri Yenile"
    };
    let _ = write!(
        html,
        r#"    <section class="panel" id="veri" data-search="chrome firefox yer imleri ice disari aktar import export sifreler ayarlar tek tik profil">
      <h2>Tarayıcı Verilerini İçe / Dışa Aktar</h2>
      <div class="row">
        <div class="row-meta"><div class="row-title">Tek Tıkla Tüm Verileri Aktar</div><div class="row-sub">Ayarlar, yer imleri ve şifreleri seçili Chrome/Edge/Firefox profilinden aktarın</div></div>
        <div class="row-inline">
          {profile_select_html}
          <button type="button" class="btn" id="refreshChromeProfilesBtn"{refresh_prof_dis}>{refresh_prof_lbl}</button>
          <button type="button" class="btn btn-primary" id="importChromeAllBtn"{import_all_dis}>{import_all_lbl}</button>
        </div>
      </div>
      <div class="row">
        <div class="row-meta"><div class="row-title">Yer İmleri</div><div class="row-sub">Chrome profilinden otomatik aktarın veya HTML dosyası kullanın</div></div>
        <div class="row-inline">
          <button type="button" class="btn" id="importChromeAutoBtn"{priv_dis}>Chrome'dan Otomatik Aktar</button>
          <button type="button" class="btn" id="importChromeHtmlBtn"{priv_dis}>HTML İçe Aktar</button>
          <button type="button" class="btn" id="exportBookmarksBtn"{priv_dis}>HTML Dışa Aktar</button>
        </div>
      </div>
      <div class="row">
        <div class="row-meta"><div class="row-title">Şifre Kasası</div><div class="row-sub">Kayıtlı şifrelerinizi yönetin veya Google/Chrome CSV aktarın</div></div>
        <div class="row-inline">
          <button type="button" class="btn" id="importPasswordsCsvSettingsBtn"{priv_dis}>Şifre CSV'si İçe Aktar</button>
          <button type="button" class="btn" data-nav="{PASSWORDS_PAGE_URL}">Şifre Kasasını Aç</button>
        </div>
      </div>
    </section>
"#
    );

    // Section 6: Gizlilik & Güncelleme
    html.push_str(
        r#"    <section class="panel" id="gizlilik" data-search="gizlilik gecmis indirilen klasor guncelleme surum notlari">
      <h2>Gizlilik &amp; Güncelleme</h2>
"#,
    );
    write_toggle_row(
        &mut html,
        "password_autosave_enabled",
        "Şifre Kaydetme Önerisi",
        "Giriş formlarında şifreleri yerel kasaya kaydetmeyi öner",
        s.password_autosave_enabled,
    );
    write_toggle_row(
        &mut html,
        "general_autofill_enabled",
        "Genel Otomatik Doldurma",
        "Adres ve form alanlarını otomatik doldur",
        s.general_autofill_enabled,
    );
    write_toggle_row(
        &mut html,
        "clear_history_on_exit",
        "Çıkışta Geçmişi Temizle",
        "Tarayıcı kapatıldığında yerel tarama geçmişini sil",
        s.clear_history_on_exit,
    );
    write_toggle_row(
        &mut html,
        "confirm_close_multiple_tabs",
        "Çoklu Sekme Kapatma Uyarısı",
        "Birden fazla sekme açıkken tarayıcıyı kapatmadan önce onay iste",
        s.confirm_close_multiple_tabs,
    );
    let _ = write!(
        html,
        r#"      <div class="row">
        <div class="row-meta"><div class="row-title">İndirme Klasörü</div><div class="row-sub mono" id="dlDirSub">{esc_dl_dir}</div></div>
        <div class="row-inline">
          <button type="button" class="btn" id="pickDownloadDirBtn">Klasör Seç</button>
          <button type="button" class="btn" id="resetDownloadDirBtn">Varsayılan</button>
        </div>
      </div>
"#
    );
    write_toggle_row(
        &mut html,
        "auto_check_updates",
        "Otomatik Güncelleme Kontrolü",
        "Yeni AnvilBrowser sürümlerini arka planda denetle",
        s.auto_check_updates,
    );
    let esc_upd_status = escape_html(if data.update.status_text.is_empty() {
        "Güncel"
    } else {
        &data.update.status_text
    });
    let integrity_text = data
        .update
        .integrity_note
        .as_deref()
        .map(str::trim)
        .unwrap_or("");
    let integrity_hidden = if integrity_text.is_empty() { " hidden" } else { "" };
    let esc_integrity = escape_html(integrity_text);
    let action_btn = if data.update.restart_ready {
        r#"<button type="button" class="btn btn-primary" id="restartBrowserBtn">Yeniden Başlat</button>"#.to_string()
    } else if let Some(ver) = &data.update.available_version {
        if data.update.missing_sha256 {
            format!(
                r#"<button type="button" class="btn btn-primary" id="openReleasePageBtn"{}>Sürüm Sayfasını Aç</button>"#,
                if data.update.busy { " disabled" } else { "" }
            )
        } else {
            format!(
                r#"<button type="button" class="btn btn-primary" id="installUpdateBtn"{}>v{} Yükle</button>"#,
                if data.update.busy { " disabled" } else { "" },
                escape_html(ver)
            )
        }
    } else {
        String::new()
    };
    let _ = write!(
        html,
        r#"      <div class="row">
        <div class="row-meta"><div class="row-title">Sürüm Durumu</div><div class="row-sub" id="updStatusText">{esc_upd_status}</div><div class="row-sub" id="updIntegrityNote"{integrity_hidden}>{esc_integrity}</div></div>
        <div class="row-inline" id="updActions">
          <button type="button" class="btn" id="checkUpdatesBtn"{chk_dis}>Kontrol Et</button>
          {action_btn}
        </div>
      </div>
"#,
        chk_dis = if data.update.busy { " disabled" } else { "" },
    );
    let (prog_hidden, prog_pct) = match data.update.download_percent {
        Some(pct) => ("", pct.min(100)),
        None => (" hidden", 0u8),
    };
    let _ = write!(
        html,
        r#"      <div class="row" id="updProgressRow"{prog_hidden}>
        <div class="grow">
          <div class="progress-track"><div class="progress-fill" id="updProgressFill" style="width:{prog_pct}%"></div></div>
          <div class="row-sub" id="updProgressLabel">İndiriliyor: %{prog_pct}</div>
        </div>
        <button type="button" class="btn btn-sm btn-danger" id="cancelUpdateBtn">İptal</button>
      </div>
"#
    );
    let notes_text = data
        .update
        .release_notes
        .as_deref()
        .map(str::trim)
        .unwrap_or("");
    let notes_hidden = if notes_text.is_empty() { " hidden" } else { "" };
    let _ = writeln!(
        html,
        r#"      <div class="notes-box" id="updNotesBox"{notes_hidden}>{}</div>
    </section>
    <section class="panel" id="kisayollar" data-search="kisayollar klavye shortcut hotkey ctrl alt shift f11 f12 sekmeler gezinme gorunum araclar">
      <h2>Klavye Kısayolları</h2>
      <div class="row-inline">
        <input id="shortcutFilter" class="inp grow" type="search" placeholder="Kısayol veya eylem filtrele (örn: sekme, Ctrl+Shift, bölünmüş)...">
      </div>
      <div class="shortcut-list" id="shortcutList">"#,
        escape_html(notes_text)
    );
    let mut cur_cat: Option<&str> = None;
    for &(cat, action_tr, keys_tr) in crate::platform::window::SHORTCUT_REFERENCE {
        if cur_cat != Some(cat) {
            if cur_cat.is_some() {
                html.push_str("        </div>\n");
            }
            let esc_cat = escape_html(cat);
            let _ = writeln!(
                html,
                r#"        <div class="shortcut-group" data-sc-cat="{esc_cat}">
          <div class="shortcut-cat">{esc_cat}</div>"#
            );
            cur_cat = Some(cat);
        }
        let esc_act = escape_html(action_tr);
        let esc_keys = escape_html(keys_tr);
        let _ = writeln!(
            html,
            r#"          <div class="shortcut-row" data-sc-search="{esc_act} {esc_keys}"><span>{esc_act}</span><kbd class="kbd">{esc_keys}</kbd></div>"#
        );
    }
    if cur_cat.is_some() {
        html.push_str("        </div>\n");
    }
    html.push_str("      </div>\n");
    let is_priv_js = if data.is_private { "true" } else { "false" };
    let _ = write!(
        html,
        r##"    </section>
  </main>
</div>
<script>
(function(){{
  const IS_PRIVATE={is_priv_js};
  const SCROLL_KEY="anvil_scroll_settings";
  const SEC_KEY="anvil_active_sec_settings";
  const setActiveNav=(secId)=>{{
    if(!secId)return;
    document.querySelectorAll("#navLinks .nav-item").forEach((x)=>x.classList.toggle("active",x.getAttribute("data-sec")===secId));
    try{{sessionStorage.setItem(SEC_KEY,secId);}}catch(_){{}}
  }};
  const saveScroll=()=>{{try{{sessionStorage.setItem(SCROLL_KEY,String(window.scrollY||0));}}catch(_){{}}}};
  const restoreScroll=()=>{{
    try{{
      const sec=sessionStorage.getItem(SEC_KEY);
      if(sec)setActiveNav(sec);
      const y=Number(sessionStorage.getItem(SCROLL_KEY)||0);
      if(y>0)window.scrollTo(0,y);
    }}catch(_){{}}
  }};
  window.addEventListener("scroll",saveScroll,{{passive:true}});
  if(document.readyState==="loading")document.addEventListener("DOMContentLoaded",restoreScroll);else restoreScroll();
  if(typeof IntersectionObserver==="function"){{
    const spy=new IntersectionObserver((entries)=>{{
      let best=null;
      for(const en of entries){{
        if(en.isIntersecting&&(!best||en.intersectionRatio>best.intersectionRatio))best=en;
      }}
      if(best&&best.target&&best.target.id)setActiveNav(best.target.id);
    }},{{rootMargin:"-12% 0px -62% 0px",threshold:[0,0.2,0.5]}});
    document.querySelectorAll("main .panel[id]").forEach((p)=>spy.observe(p));
  }}
  const post=(m)=>{{saveScroll();try{{window.chrome.webview.postMessage(JSON.stringify(m));}}catch(_){{}}}};
  const normalizeHttpOrBare=(raw)=>{{
    let u=(raw||"").trim();
    if(!u)return null;
    if(!/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(u)&&u.includes(".")&&!/\s/.test(u)){{u="https://"+u;}}
    try{{const p=new URL(u);if((p.protocol==="http:"||p.protocol==="https:")&&p.hostname)return u;}}catch(_){{}}
    return null;
  }};
  const showErr=(el,msg)=>{{if(!el)return;if(msg){{el.textContent=msg;el.hidden=false;}}else{{el.hidden=true;}}}};
  const renderChips=(containerId,domains,attrName,emptyText,disabled)=>{{
    const el=document.getElementById(containerId);
    if(!el)return;
    el.textContent="";
    if(!Array.isArray(domains)||domains.length===0){{
      const m=document.createElement("span");m.className="muted";m.textContent=emptyText;el.appendChild(m);return;
    }}
    domains.forEach((dom)=>{{
      const chip=document.createElement("span");chip.className="chip";
      chip.appendChild(document.createTextNode(dom+" "));
      const btn=document.createElement("button");btn.type="button";btn.className="chip-x";btn.setAttribute(attrName,dom);btn.title="Kaldır";btn.textContent="x";
      if(disabled)btn.disabled=true;
      chip.appendChild(btn);
      el.appendChild(chip);
    }});
  }};
  const renderSitePerms=(perms)=>{{
    const list=document.getElementById("sitePermsList");
    if(!list)return;
    list.textContent="";
    if(!Array.isArray(perms)||perms.length===0){{
      const m=document.createElement("div");m.className="muted";m.textContent="Kaydedilmiş özel site izni yok.";list.appendChild(m);return;
    }}
    perms.forEach((p)=>{{
      const row=document.createElement("div");row.className="list-row";
      const sp=document.createElement("span");sp.className="grow";
      const st=document.createElement("strong");st.textContent=p.origin||"";
      const mu=document.createElement("span");mu.className="muted";mu.textContent=" · "+(p.label||p.permission||"");
      sp.appendChild(st);sp.appendChild(mu);
      const badge=document.createElement("span");badge.className="pill-badge";badge.textContent=p.allowed?"İzin Verildi":"Engellendi";
      const allowBtn=document.createElement("button");allowBtn.type="button";allowBtn.className=p.allowed?"btn btn-sm btn-primary":"btn btn-sm";allowBtn.textContent="İzin Ver";
      allowBtn.setAttribute("data-set-perm-origin",p.origin||"");allowBtn.setAttribute("data-set-perm-key",p.permission||"");allowBtn.setAttribute("data-set-perm-allow","true");
      if(IS_PRIVATE)allowBtn.disabled=true;
      const blockBtn=document.createElement("button");blockBtn.type="button";blockBtn.className=!p.allowed?"btn btn-sm btn-danger":"btn btn-sm";blockBtn.textContent="Engelle";
      blockBtn.setAttribute("data-set-perm-origin",p.origin||"");blockBtn.setAttribute("data-set-perm-key",p.permission||"");blockBtn.setAttribute("data-set-perm-allow","false");
      if(IS_PRIVATE)blockBtn.disabled=true;
      const rstBtn=document.createElement("button");rstBtn.type="button";rstBtn.className="btn btn-sm";rstBtn.textContent="Sıfırla";
      rstBtn.setAttribute("data-reset-origin",p.origin||"");rstBtn.setAttribute("data-reset-perm",p.permission||"");
      if(IS_PRIVATE)rstBtn.disabled=true;
      row.appendChild(sp);row.appendChild(badge);row.appendChild(allowBtn);row.appendChild(blockBtn);row.appendChild(rstBtn);
      list.appendChild(row);
    }});
  }};
  const ANIM_SCALE_MAP={{off:0,fast:0.6,normal:1.0,smooth:1.45,cinematic:1.95}};
  window.__anvilPatchSettings=(patch)=>{{
    if(!patch||typeof patch!=="object")return;
    if(patch.toggles&&typeof patch.toggles==="object"){{
      Object.keys(patch.toggles).forEach((k)=>{{
        const on=Boolean(patch.toggles[k]);
        const btn=document.querySelector('[data-toggle="'+k+'"]');
        if(btn){{btn.classList.toggle("on",on);btn.setAttribute("aria-checked",on?"true":"false");}}
      }});
    }}
    if(typeof patch.startup_behavior==="string"){{
      document.querySelectorAll("[data-startup]").forEach((b)=>b.classList.toggle("active",b.getAttribute("data-startup")===patch.startup_behavior));
    }}
    if(typeof patch.new_tab_behavior==="string"){{
      document.querySelectorAll("[data-newtab]").forEach((b)=>b.classList.toggle("active",b.getAttribute("data-newtab")===patch.new_tab_behavior));
    }}
    if(typeof patch.homepage_url==="string"){{
      const hi=document.getElementById("homepageInput");
      if(hi&&document.activeElement!==hi)hi.value=patch.homepage_url;
    }}
    if(typeof patch.search_engine==="string"){{
      const es=document.getElementById("engineSelect");
      if(es)es.value=patch.search_engine;
    }}
    if(Object.prototype.hasOwnProperty.call(patch,"custom_search_url")){{
      const ci=document.getElementById("customSearchInput");
      if(ci&&document.activeElement!==ci)ci.value=patch.custom_search_url||"";
    }}
    if(typeof patch.tab_bar_position==="string"){{
      document.querySelectorAll("[data-tabpos]").forEach((b)=>b.classList.toggle("active",b.getAttribute("data-tabpos")===patch.tab_bar_position));
    }}
    if(typeof patch.sidebar_expanded==="boolean"){{
      const want=patch.sidebar_expanded?"true":"false";
      document.querySelectorAll("[data-sidebar]").forEach((b)=>b.classList.toggle("active",b.getAttribute("data-sidebar")===want));
    }}
    if(typeof patch.animation_speed==="string"){{
      document.querySelectorAll("[data-animspeed]").forEach((b)=>b.classList.toggle("active",b.getAttribute("data-animspeed")===patch.animation_speed));
      const sc=ANIM_SCALE_MAP[patch.animation_speed];
      if(typeof sc==="number"){{
        const eff=document.body.classList.contains("game-mode")?0:sc;
        document.documentElement.style.setProperty("--anim-scale",eff.toFixed(2));
        document.body.classList.toggle("anim-off",eff<=0.001);
      }}
    }}
    if(typeof patch.game_flow_mode==="boolean"){{
      document.body.classList.toggle("game-mode",patch.game_flow_mode);
      if(patch.game_flow_mode){{
        document.documentElement.style.setProperty("--anim-scale","0.00");
        document.body.classList.add("anim-off");
      }}
    }}
    if(typeof patch.default_zoom_percent==="number"){{
      const z=Math.max(50,Math.min(200,Math.round(patch.default_zoom_percent)));
      const zr=document.getElementById("zoomRange"),zv=document.getElementById("zoomVal");
      if(zr)zr.value=String(z);
      if(zv)zv.textContent=z+"%";
      document.querySelectorAll("[data-zoom-preset]").forEach((b)=>b.classList.toggle("active",Number(b.getAttribute("data-zoom-preset"))===z));
    }}
    if(typeof patch.gpu_acceleration==="string"){{
      document.querySelectorAll("[data-gpumode]").forEach((b)=>b.classList.toggle("active",b.getAttribute("data-gpumode")===patch.gpu_acceleration));
    }}
    if(typeof patch.auto_sleep_minutes==="number"){{
      document.querySelectorAll("[data-autosleep]").forEach((b)=>b.classList.toggle("active",Number(b.getAttribute("data-autosleep"))===patch.auto_sleep_minutes));
    }}
    if(typeof patch.workspace_grace_seconds==="number"){{
      document.querySelectorAll("[data-wsgrace]").forEach((b)=>b.classList.toggle("active",Number(b.getAttribute("data-wsgrace"))===patch.workspace_grace_seconds));
    }}
    if(Array.isArray(patch.never_sleep_domains)){{
      renderChips("neverSleepChips",patch.never_sleep_domains,"data-rm-never-sleep","Korunan alan adı yok.",IS_PRIVATE);
    }}
    if(Array.isArray(patch.adblock_paused_domains)){{
      renderChips("adblockPausedChips",patch.adblock_paused_domains,"data-unpause-domain","Duraklatılan site yok.",false);
    }}
    if(typeof patch.adblock_refresh_status==="string"){{
      const st=document.getElementById("adblockRefreshStatus");
      if(st)st.textContent=patch.adblock_refresh_status;
    }}
    if(typeof patch.adblock_refreshing==="boolean"){{
      const rb=document.getElementById("refreshAdblockBtn");
      if(rb){{rb.disabled=patch.adblock_refreshing;rb.textContent=patch.adblock_refreshing?"Güncelleniyor...":"Listeleri Yenile";}}
    }}
    if(Array.isArray(patch.site_permissions)){{
      renderSitePerms(patch.site_permissions);
    }}
    if(Object.prototype.hasOwnProperty.call(patch,"chrome_profiles")||typeof patch.chrome_profiles_loading==="boolean"){{
      const loading=Boolean(patch.chrome_profiles_loading);
      const list=Array.isArray(patch.chrome_profiles)?patch.chrome_profiles:null;
      const sel=document.getElementById("chromeProfileSelect");
      if(sel){{
        const prevVal=sel.value;
        sel.textContent="";
        if(loading&&(!list||list.length===0)){{
          sel.disabled=true;
          const o=document.createElement("option");o.value="";o.textContent="Profiller taranıyor...";sel.appendChild(o);
        }}else if(!list||list.length===0){{
          sel.disabled=true;
          const o=document.createElement("option");o.value="";o.textContent="Profil bulunamadı (HTML / CSV kullanın)";sel.appendChild(o);
        }}else{{
          sel.disabled=IS_PRIVATE||Boolean(patch.chrome_all_importing);
          list.forEach((p,idx)=>{{
            const o=document.createElement("option");o.value=String(p.id||"");o.textContent=String(p.label||"");
            if(idx===0)o.selected=true;
            sel.appendChild(o);
          }});
          if(list.length>1){{
            const allOpt=document.createElement("option");allOpt.value="__all__";allOpt.textContent="Tüm Profiller (Hepsini Birleştir)";
            sel.appendChild(allOpt);
          }}
          if(prevVal&&Array.from(sel.options).some((o)=>o.value===prevVal))sel.value=prevVal;
        }}
      }}
      const rbtn=document.getElementById("refreshChromeProfilesBtn");
      if(rbtn){{
        rbtn.disabled=IS_PRIVATE||loading;
        rbtn.textContent=loading?"Taranıyor...":"Profilleri Yenile";
      }}
    }}
    if(typeof patch.download_dir==="string"){{
      const d=document.getElementById("dlDirSub");
      if(d)d.textContent=patch.download_dir||"Varsayılan (İndirilenler)";
    }}
    if(Object.prototype.hasOwnProperty.call(patch,"status_message")){{
      const b=document.getElementById("settingsStatusBanner");
      if(b){{
        const m=patch.status_message?String(patch.status_message).trim():"";
        b.textContent=m;b.hidden=!m;
      }}
    }}
    if(patch.update&&typeof patch.update==="object"){{
      const u=patch.update;
      const st=document.getElementById("updStatusText");
      if(st&&typeof u.status_text==="string")st.textContent=u.status_text||"Güncel";
      const note=document.getElementById("updIntegrityNote");
      if(note){{
        const nt=(u.integrity_note&&String(u.integrity_note).trim())||"";
        note.textContent=nt;note.hidden=!nt;
      }}
      const acts=document.getElementById("updActions");
      const chk=document.getElementById("checkUpdatesBtn");
      if(chk)chk.disabled=Boolean(u.busy);
      if(acts){{
        const oldInst=document.getElementById("installUpdateBtn");if(oldInst)oldInst.remove();
        const oldRel=document.getElementById("openReleasePageBtn");if(oldRel)oldRel.remove();
        const oldRest=document.getElementById("restartBrowserBtn");if(oldRest)oldRest.remove();
        if(u.restart_ready){{
          const b=document.createElement("button");b.type="button";b.className="btn btn-primary";b.id="restartBrowserBtn";b.textContent="Yeniden Başlat";
          acts.appendChild(b);
        }}else if(u.available_version){{
          const b=document.createElement("button");b.type="button";b.className="btn btn-primary";
          if(u.missing_sha256){{
            b.id="openReleasePageBtn";b.textContent="Sürüm Sayfasını Aç";
          }}else{{
            b.id="installUpdateBtn";b.textContent="v"+String(u.available_version)+" Yükle";
          }}
          if(u.busy)b.disabled=true;
          acts.appendChild(b);
        }}
      }}
      const pr=document.getElementById("updProgressRow"),pf=document.getElementById("updProgressFill"),pl=document.getElementById("updProgressLabel");
      if(pr){{
        if(typeof u.download_percent==="number"&&isFinite(u.download_percent)){{
          const p=Math.max(0,Math.min(100,Math.round(u.download_percent)));
          pr.hidden=false;
          if(pf)pf.style.width=p+"%";
          if(pl)pl.textContent="İndiriliyor: %"+p;
        }}else{{
          pr.hidden=true;
        }}
      }}
      const nb=document.getElementById("updNotesBox");
      if(nb){{
        const rn=(u.release_notes&&String(u.release_notes).trim())||"";
        nb.textContent=rn;nb.hidden=!rn;
      }}
    }}
  }};
  const q=document.getElementById("settingsSearch");
  const clearFilter=()=>{{
    if(q)q.value="";
    document.querySelectorAll(".panel").forEach((p)=>{{p.hidden=false;}});
  }};
  if(q)q.addEventListener("input",()=>{{
    const needle=q.value.trim().toLocaleLowerCase("tr-TR");
    document.querySelectorAll(".panel").forEach((p)=>{{
      const hay=((p.getAttribute("data-search")||"")+" "+p.textContent).toLocaleLowerCase("tr-TR");
      p.hidden=Boolean(needle)&&!hay.includes(needle);
    }});
  }});
  document.querySelectorAll("#navLinks .nav-item").forEach((a)=>a.addEventListener("click",(e)=>{{
    e.preventDefault();
    clearFilter();
    const secId=a.getAttribute("data-sec");
    setActiveNav(secId);
    const target=secId&&document.getElementById(secId);
    if(target)target.scrollIntoView({{behavior:"smooth",block:"start"}});
  }}));
  document.querySelectorAll("[data-nav]").forEach((b)=>b.addEventListener("click",()=>post({{type:"navigate",url:b.getAttribute("data-nav")}})));
  document.querySelectorAll("[data-startup]").forEach((b)=>b.addEventListener("click",()=>post({{type:"set_startup_behavior",behavior:b.getAttribute("data-startup")}})));
  document.querySelectorAll("[data-newtab]").forEach((b)=>b.addEventListener("click",()=>post({{type:"set_new_tab_behavior",behavior:b.getAttribute("data-newtab")}})));
  document.querySelectorAll("[data-gpumode]").forEach((b)=>b.addEventListener("click",()=>{{if(!b.disabled)post({{type:"set_gpu_acceleration",mode:b.getAttribute("data-gpumode")}});}}));
  document.querySelectorAll("[data-autosleep]").forEach((b)=>b.addEventListener("click",()=>post({{type:"set_auto_sleep_minutes",minutes:Number(b.getAttribute("data-autosleep"))}})));
  document.querySelectorAll("[data-wsgrace]").forEach((b)=>b.addEventListener("click",()=>post({{type:"set_workspace_grace_seconds",seconds:Number(b.getAttribute("data-wsgrace"))}})));
  const sh=document.getElementById("saveHomepageBtn"),hi=document.getElementById("homepageInput"),hErr=document.getElementById("homepageErr");
  const submitHomepage=()=>{{
    if(!hi)return;
    const raw=hi.value.trim();
    const lc=raw.toLowerCase();
    const validInternal=["anvil://home","anvil://settings","anvil://passwords","anvil://history","anvil://downloads","about:blank"].includes(lc);
    const u=validInternal?lc:normalizeHttpOrBare(raw);
    if(!u){{showErr(hErr,"Geçerli bir adres girin (örn: anvil://home veya https://example.com).");return;}}
    showErr(hErr,"");
    post({{type:"set_homepage",url:u}});
  }};
  if(sh&&hi){{
    sh.addEventListener("click",submitHomepage);
    hi.addEventListener("keydown",(e)=>{{if(e.key==="Enter"){{e.preventDefault();submitHomepage();}}}});
  }}
  const es=document.getElementById("engineSelect");
  if(es)es.addEventListener("change",()=>post({{type:"set_search_engine",engine:es.value}}));
  const sc=document.getElementById("saveCustomSearchBtn"),ci=document.getElementById("customSearchInput"),cErr=document.getElementById("customSearchErr");
  const submitCustomSearch=()=>{{
    if(!ci)return;
    const u=ci.value.trim();
    if(!u){{showErr(cErr,"");post({{type:"set_custom_search_url",url:null}});return;}}
    if(!u.includes("{{query}}")){{showErr(cErr,"URL içinde {{query}} yer tutucusu bulunmalıdır.");return;}}
    const probe=normalizeHttpOrBare(u.replace("{{query}}","test"));
    if(!probe){{showErr(cErr,"Geçerli bir http/https arama URL'si girin.");return;}}
    showErr(cErr,"");
    post({{type:"set_custom_search_url",url:u.includes("://")?u:("https://"+u)}});
  }};
  if(sc&&ci){{
    sc.addEventListener("click",submitCustomSearch);
    ci.addEventListener("keydown",(e)=>{{if(e.key==="Enter"){{e.preventDefault();submitCustomSearch();}}}});
  }}
  const nsi=document.getElementById("neverSleepInput"),nsb=document.getElementById("addNeverSleepBtn"),nsErr=document.getElementById("neverSleepErr");
  const submitNeverSleep=()=>{{
    if(!nsi)return;
    const raw=nsi.value.trim();
    if(!raw||/\s/.test(raw)||(!raw.includes(".")&&raw.toLowerCase()!=="localhost")){{
      showErr(nsErr,"Geçerli bir alan adı girin (örn: labs.google veya *.example.com).");
      return;
    }}
    showErr(nsErr,"");
    post({{type:"add_never_sleep_domain",domain:raw}});
    nsi.value="";
  }};
  if(nsb&&nsi){{
    nsb.addEventListener("click",submitNeverSleep);
    nsi.addEventListener("keydown",(e)=>{{if(e.key==="Enter"){{e.preventDefault();submitNeverSleep();}}}});
  }}
  const nsChips=document.getElementById("neverSleepChips");
  if(nsChips)nsChips.addEventListener("click",(e)=>{{
    const b=e.target.closest("[data-rm-never-sleep]");
    if(b&&!b.disabled)post({{type:"remove_never_sleep_domain",domain:b.getAttribute("data-rm-never-sleep")}});
  }});
  document.querySelectorAll("[data-theme]").forEach((b)=>b.addEventListener("click",()=>post({{type:"set_theme",theme_id:b.getAttribute("data-theme")}})));
  document.querySelectorAll("[data-tabpos]").forEach((b)=>b.addEventListener("click",()=>post({{type:"set_tab_bar_position",position:b.getAttribute("data-tabpos")}})));
  document.querySelectorAll("[data-sidebar]").forEach((b)=>b.addEventListener("click",()=>post({{type:"set_sidebar_expanded",expanded:b.getAttribute("data-sidebar")==="true"}})));
  document.querySelectorAll("[data-animspeed]").forEach((b)=>b.addEventListener("click",()=>post({{type:"set_animation_speed",speed:b.getAttribute("data-animspeed")}})));
  const zr=document.getElementById("zoomRange"),zv=document.getElementById("zoomVal");
  if(zr&&zv){{
    zr.addEventListener("input",()=>{{zv.textContent=zr.value+"%";}});
    zr.addEventListener("change",()=>post({{type:"set_default_zoom_percent",percent:Number(zr.value)}}));
  }}
  document.querySelectorAll("[data-zoom-preset]").forEach((b)=>b.addEventListener("click",()=>{{
    const pct=Number(b.getAttribute("data-zoom-preset"));
    if(zr)zr.value=String(pct);
    if(zv)zv.textContent=pct+"%";
    post({{type:"set_default_zoom_percent",percent:pct}});
  }}));
  document.querySelectorAll("[data-toggle]").forEach((b)=>b.addEventListener("click",()=>{{
    if(b.disabled)return;
    const on=b.getAttribute("aria-checked")==="true";
    post({{type:"set_toggle",key:b.getAttribute("data-toggle"),value:!on}});
  }}));
  const aw=document.getElementById("addWsBtn"),wn=document.getElementById("newWsName");
  const submitAddWs=()=>{{if(wn&&wn.value.trim()){{post({{type:"add_workspace",name:wn.value.trim()}});wn.value="";}}}};
  if(aw&&wn){{
    aw.addEventListener("click",submitAddWs);
    wn.addEventListener("keydown",(e)=>{{if(e.key==="Enter"){{e.preventDefault();submitAddWs();}}}});
  }}
  document.querySelectorAll("[data-ws-rename]").forEach((b)=>{{
    const row=b.closest("[data-ws-id]"),inp=row&&row.querySelector(".ws-name-inp");
    const submitRename=()=>{{const id=Number(b.getAttribute("data-ws-rename"));if(inp&&inp.value.trim())post({{type:"rename_workspace",id,name:inp.value.trim()}});}};
    b.addEventListener("click",submitRename);
    if(inp)inp.addEventListener("keydown",(e)=>{{if(e.key==="Enter"){{e.preventDefault();submitRename();}}}});
  }});
  document.querySelectorAll("[data-ws-del]").forEach((b)=>b.addEventListener("click",()=>{{
    if(b.disabled)return;
    if(b.getAttribute("data-armed")==="1"){{
      b.setAttribute("data-armed","0");b.textContent="Sil";
      post({{type:"delete_workspace",id:Number(b.getAttribute("data-ws-del"))}});
    }}else{{
      b.setAttribute("data-armed","1");b.textContent="Emin misiniz?";
      setTimeout(()=>{{if(b.getAttribute("data-armed")==="1"){{b.setAttribute("data-armed","0");b.textContent="Sil";}}}},4000);
    }}
  }}));
  const rb=document.getElementById("refreshAdblockBtn");
  if(rb)rb.addEventListener("click",()=>post({{type:"refresh_adblock_lists"}}));
  const sr=document.getElementById("saveAdblockRulesBtn"),rt=document.getElementById("customAdblockRules");
  if(sr&&rt)sr.addEventListener("click",()=>post({{type:"set_custom_adblock_rules",rules:rt.value.split(/\r?\n/)}}));
  const apChips=document.getElementById("adblockPausedChips");
  if(apChips)apChips.addEventListener("click",(e)=>{{
    const b=e.target.closest("[data-unpause-domain]");
    if(b)post({{type:"remove_adblock_paused_domain",domain:b.getAttribute("data-unpause-domain")}});
  }});
  const spList=document.getElementById("sitePermsList");
  if(spList)spList.addEventListener("click",(e)=>{{
    const setBtn=e.target.closest("[data-set-perm-origin]");
    if(setBtn&&!setBtn.disabled){{
      post({{type:"set_site_permission",origin:setBtn.getAttribute("data-set-perm-origin"),permission:setBtn.getAttribute("data-set-perm-key"),allowed:setBtn.getAttribute("data-set-perm-allow")==="true"}});
      return;
    }}
    const rst=e.target.closest("[data-reset-origin]");
    if(rst&&!rst.disabled)post({{type:"reset_site_permission",origin:rst.getAttribute("data-reset-origin"),permission:rst.getAttribute("data-reset-perm")}});
  }});
  const bind=(id,msg)=>{{const el=document.getElementById(id);if(el)el.addEventListener("click",()=>post(msg));}};
  const ica=document.getElementById("importChromeAllBtn"),cps=document.getElementById("chromeProfileSelect");
  const selectedProfileId=()=>(cps&&cps.value)?cps.value:null;
  if(ica)ica.addEventListener("click",()=>post({{type:"import_chrome_all",profile_id:selectedProfileId()}}));
  const icAuto=document.getElementById("importChromeAutoBtn");
  if(icAuto)icAuto.addEventListener("click",()=>post({{type:"import_chrome_bookmarks_auto",profile_id:selectedProfileId()}}));
  bind("openDefaultAppsBtn",{{type:"open_default_apps_settings"}});
  bind("refreshChromeProfilesBtn",{{type:"refresh_chrome_profiles"}});
  bind("importPasswordsCsvSettingsBtn",{{type:"import_passwords_csv"}});
  bind("importChromeHtmlBtn",{{type:"import_chrome_bookmarks_html"}});
  bind("exportBookmarksBtn",{{type:"export_bookmarks_html"}});
  bind("pickDownloadDirBtn",{{type:"pick_download_dir"}});
  bind("resetDownloadDirBtn",{{type:"reset_download_dir"}});
  bind("cancelUpdateBtn",{{type:"cancel_update_download"}});
  const updActs=document.getElementById("updActions");
  if(updActs)updActs.addEventListener("click",(e)=>{{
    const b=e.target.closest("button");
    if(!b||b.disabled)return;
    if(b.id==="checkUpdatesBtn")post({{type:"check_for_updates"}});
    else if(b.id==="installUpdateBtn")post({{type:"install_update"}});
    else if(b.id==="openReleasePageBtn")post({{type:"open_release_page"}});
    else if(b.id==="restartBrowserBtn")post({{type:"restart_browser"}});
  }});
  const scFilter=document.getElementById("shortcutFilter");
  if(scFilter)scFilter.addEventListener("input",()=>{{
    const needle=scFilter.value.trim().toLocaleLowerCase("tr-TR");
    document.querySelectorAll("#shortcutList .shortcut-group").forEach((grp)=>{{
      let any=false;
      grp.querySelectorAll(".shortcut-row").forEach((row)=>{{
        const hay=(row.getAttribute("data-sc-search")||"").toLocaleLowerCase("tr-TR");
        const show=!needle||hay.includes(needle);
        row.hidden=!show;
        if(show)any=true;
      }});
      grp.hidden=!any;
    }});
  }});
}})();
</script>
</body>
</html>
"##,
    );
    html
}

/// Validates and normalizes a password entry's navigation URL strictly to `http://` or `https://`.
///
/// Uses `url` if it parses as `http://` or `https://`, otherwise builds `https://{host}/` when
/// `host` is a valid hostname. Explicitly rejects `javascript:`, `data:`, `file:`, and malformed values.
pub fn password_entry_nav_url(url: &str, host: &str) -> Option<String> {
    let trimmed_url = url.trim();
    if !trimmed_url.is_empty() {
        if let Some(valid) = validate_http_url(trimmed_url) {
            return Some(valid);
        }
        if trimmed_url.contains("://") || url::Url::parse(trimmed_url).is_ok() {
            return None;
        }
    }
    let trimmed_host = host.trim().trim_end_matches('.');
    if trimmed_host.is_empty()
        || trimmed_host.chars().count() > 255
        || trimmed_host.chars().any(|c| {
            c.is_control()
                || c.is_whitespace()
                || matches!(c, '/' | '\\' | '?' | '#' | '@' | '<' | '>' | '"' | '\'')
        })
        || trimmed_host.starts_with('.')
        || trimmed_host.contains("..")
    {
        return None;
    }
    if let Some((before_colon, after_colon)) = trimmed_host.rsplit_once(':') {
        let is_ipv6_bare = trimmed_host.starts_with('[') && trimmed_host.ends_with(']');
        let is_port = !after_colon.is_empty()
            && after_colon.len() <= 5
            && after_colon.bytes().all(|b| b.is_ascii_digit())
            && !before_colon.is_empty();
        if !is_ipv6_bare && !is_port {
            return None;
        }
    }
    let candidate = format!("https://{trimmed_host}/");
    let parsed = url::Url::parse(&candidate).ok()?;
    if matches!(parsed.scheme(), "http" | "https")
        && parsed.host_str().is_some()
        && parsed.username().is_empty()
        && parsed.password().is_none()
    {
        validate_http_url(parsed.as_str())
    } else {
        None
    }
}

pub fn render_passwords_html(data: &PasswordsPageData<'_>) -> String {
    let mut html = String::with_capacity(20 * 1024);
    write_page_head(
        &mut html,
        "AnvilBrowser — Şifre Kasası",
        data.theme,
        data.animation_speed,
        data.game_mode,
        INTERNAL_LIST_CSS,
    );
    let priv_banner = if data.is_private {
        r#"<div class="status-banner private-banner">Gizli pencerede kalıcı veri kaydı ve içe aktarma devre dışıdır.</div>"#
    } else {
        ""
    };
    let status = data
        .status_message
        .filter(|s| !s.trim().is_empty())
        .map(|s| format!(r#"<div class="status-banner" id="pwStatusBanner">{}</div>"#, escape_html(s)))
        .unwrap_or_else(|| r#"<div class="status-banner" id="pwStatusBanner" hidden></div>"#.to_string());
    let priv_dis = if data.is_private { " disabled" } else { "" };
    let import_all_dis = if data.is_private || data.chrome_all_importing {
        " disabled"
    } else {
        ""
    };
    let import_all_lbl = if data.chrome_all_importing {
        "Aktarılıyor..."
    } else {
        "Chrome'dan Aktar"
    };
    let esc_query = escape_html(data.search_query);
    let count_badge = if data.total_count > data.entries.len() {
        format!(
            r#"<span class="mono-pill" id="pwCountBadge">{} / {}</span>"#,
            data.entries.len(),
            data.total_count
        )
    } else {
        r#"<span class="mono-pill" id="pwCountBadge" hidden></span>"#.to_string()
    };

    let _ = write!(
        html,
        r#"<div class="container">
  <header class="hdr">
    <div>
      <h1>Şifre Kasası</h1>
      <p class="sub">Şifreler yerel DPAPI şifrelemesi ile korunur; HTML içinde asla açık metin olarak tutulmaz.</p>
    </div>
    <div class="row-inline">
      <button type="button" class="btn" id="importChromeAllPwBtn"{import_all_dis}>{import_all_lbl}</button>
      <button type="button" class="btn" id="importCsvBtn"{priv_dis}>CSV İçe Aktar</button>
      <button type="button" class="btn" id="exportCsvBtn"{priv_dis}>CSV Dışa Aktar</button>
      <button type="button" class="btn btn-primary" id="toggleAddPwBtn"{priv_dis}>+ Yeni Şifre Ekle</button>
    </div>
  </header>
  {priv_banner}
  {status}
  <form id="addPwForm" class="panel form-grid" hidden>
    <input id="pwSite" class="inp" type="text" placeholder="Site adı">
    <input id="pwUrl" class="inp" type="text" placeholder="https://example.com veya github.com" required>
    <input id="pwUser" class="inp" type="text" placeholder="Kullanıcı adı / E-posta">
    <div class="pw-input-wrap">
      <input id="pwPass" class="inp grow" type="password" placeholder="Şifre" required>
      <button type="button" class="btn btn-sm" id="pwEyeBtn" aria-label="Şifreyi göster veya gizle" title="Göster / Gizle">Göster</button>
      <button type="button" class="btn btn-sm" id="pwGenBtn" title="Güçlü rastgele şifre üret (20 karakter)">Üret</button>
    </div>
    <input id="pwNote" class="inp span-2" type="text" placeholder="Not (isteğe bağlı)">
    <div class="form-err span-2" id="addPwErr" hidden></div>
    <div class="row-inline end span-2">
      <button type="button" class="btn" id="cancelAddPwBtn">Vazgeç</button>
      <button type="submit" class="btn btn-primary">Kaydet</button>
    </div>
  </form>
  <div class="toolbar">
    <input id="pwSearch" class="inp grow" type="search" value="{esc_query}" placeholder="Site, alan adı veya kullanıcı ara...">
    {count_badge}
    <button type="button" class="btn btn-danger" id="clearAllPwBtn" data-armed="0"{priv_dis}>Tüm Şifreleri Sil</button>
  </div>
  <div class="panel list" id="pwList">
"#
    );

    if data.entries.is_empty() {
        html.push_str(r#"    <div class="empty-msg">Henüz kayıtlı şifre yok.</div>"#);
    } else {
        for e in data.entries {
            let esc_site = escape_html(&e.site_name);
            let esc_host = escape_html(&e.host);
            let esc_url = escape_html(&e.url);
            let esc_user = escape_html(&e.username);
            let esc_note = escape_html(&e.note);
            let display_site = if e.site_name.trim().is_empty() {
                &esc_host
            } else {
                &esc_site
            };
            let nav_url = password_entry_nav_url(&e.url, &e.host);
            let title_inner = match nav_url.as_deref() {
                Some(nav) => {
                    let esc_nav = escape_html(nav);
                    format!(
                        r#"<button type="button" class="pw-site-link" data-pw-open="{esc_nav}" title="{esc_nav}">{display_site}</button>"#
                    )
                }
                None => display_site.clone(),
            };
            let open_btn_html = match nav_url.as_deref() {
                Some(nav) => {
                    let esc_nav = escape_html(nav);
                    format!(
                        r#"<button type="button" class="btn btn-sm" data-pw-open="{esc_nav}" title="{esc_nav}">Siteye Git</button>
        "#
                    )
                }
                None => String::new(),
            };
            let _ = write!(
                html,
                r#"    <div class="entry" data-id="{id}" data-search="{esc_site} {esc_host} {esc_user}" data-site="{esc_site}" data-url="{esc_url}" data-user="{esc_user}" data-note="{esc_note}">
      <div class="grow">
        <div class="entry-title">{title_inner} <span class="muted">({esc_host})</span></div>
        <div class="entry-sub">{esc_user}</div>
        <div class="pw-reveal mono" id="pw-val-{id}">••••••••</div>
      </div>
      <div class="row-inline">
        {open_btn_html}<button type="button" class="btn btn-sm" data-act="reveal" data-id="{id}" data-revealed="0">Göster</button>
        <button type="button" class="btn btn-sm" data-act="copy" data-id="{id}">Kopyala</button>
        <button type="button" class="btn btn-sm" data-act="edit" data-id="{id}"{priv_dis}>Düzenle</button>
        <button type="button" class="btn btn-sm btn-danger" data-act="delete" data-id="{id}"{priv_dis}>Sil</button>
      </div>
    </div>
"#,
                id = e.id
            );
        }
    }

    let is_priv_js = if data.is_private { "true" } else { "false" };
    let _ = write!(
        html,
        r##"  </div>
</div>
<script>
(function(){{
  const IS_PRIVATE={is_priv_js};
  const SCROLL_KEY="anvil_scroll_passwords";
  const saveScroll=()=>{{try{{sessionStorage.setItem(SCROLL_KEY,String(window.scrollY||0));}}catch(_){{}}}};
  const restoreScroll=()=>{{
    try{{
      const y=Number(sessionStorage.getItem(SCROLL_KEY)||0);
      if(y>0){{window.scrollTo(0,y);requestAnimationFrame(()=>window.scrollTo(0,y));}}
    }}catch(_){{}}
  }};
  window.addEventListener("scroll",saveScroll,{{passive:true}});
  if(document.readyState==="loading")document.addEventListener("DOMContentLoaded",restoreScroll);else restoreScroll();
  const post=(m)=>{{saveScroll();try{{window.chrome.webview.postMessage(JSON.stringify(m));}}catch(_){{}}}};
  const normalizeHttp=(raw)=>{{
    let u=(raw||"").trim();
    if(!u)return null;
    if(!/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(u)&&u.includes(".")&&!/\s/.test(u)){{u="https://"+u;}}
    try{{const p=new URL(u);if((p.protocol==="http:"||p.protocol==="https:")&&p.hostname)return u;}}catch(_){{}}
    return null;
  }};
  const resolvePasswordNavUrl=(rawUrl,rawHost)=>{{
    const u=(rawUrl||"").trim();
    if(u){{
      try{{
        const p=new URL(u);
        if((p.protocol==="http:"||p.protocol==="https:")&&p.hostname)return u;
        return null;
      }}catch(_){{
        if(u.includes("://"))return null;
      }}
    }}
    const h=(rawHost||"").trim().replace(/\.+$/,"");
    if(!h||/[\s/\\?#@<>'"]/.test(h)||h.startsWith(".")||h.includes(".."))return null;
    if(h.includes(":")&&!(h.startsWith("[")&&h.endsWith("]"))){{
      const idx=h.lastIndexOf(":");
      const port=h.slice(idx+1);
      if(!/^\d{{1,5}}$/.test(port)||idx===0)return null;
    }}
    try{{
      const p=new URL("https://"+h+"/");
      if(p.protocol==="https:"&&p.hostname&&!p.username&&!p.password)return p.href;
    }}catch(_){{}}
    return null;
  }};
  const generateStrongPassword=(len)=>{{
    const n=Math.max(16,len||20);
    const sets=["ABCDEFGHJKLMNPQRSTUVWXYZ","abcdefghijkmnopqrstuvwxyz","23456789","!@#$%^&*-_=+?"];
    const all=sets.join("");
    const buf=new Uint32Array(n*2);
    crypto.getRandomValues(buf);
    const out=[];
    for(let i=0;i<sets.length;i++)out.push(sets[i][buf[i]%sets[i].length]);
    for(let i=sets.length;i<n;i++)out.push(all[buf[i]%all.length]);
    for(let i=out.length-1;i>0;i--){{
      const j=buf[n+i]%(i+1);
      const tmp=out[i];out[i]=out[j];out[j]=tmp;
    }}
    return out.join("");
  }};
  const bindPasswordHelpers=(inp,eyeBtn,genBtn)=>{{
    if(eyeBtn&&inp)eyeBtn.addEventListener("click",()=>{{
      const show=inp.type==="password";
      inp.type=show?"text":"password";
      eyeBtn.textContent=show?"Gizle":"Göster";
    }});
    if(genBtn&&inp)genBtn.addEventListener("click",()=>{{
      inp.value=generateStrongPassword(20);
      inp.type="text";
      if(eyeBtn)eyeBtn.textContent="Gizle";
      inp.focus();
    }});
  }};
  bindPasswordHelpers(document.getElementById("pwPass"),document.getElementById("pwEyeBtn"),document.getElementById("pwGenBtn"));
  const revealTimers=new Map();
  const copyTimers=new Map();
  const maskPassword=(id)=>{{
    const t=revealTimers.get(id);
    if(t){{clearTimeout(t);revealTimers.delete(id);}}
    const el=document.getElementById("pw-val-"+id);
    if(el)el.textContent="••••••••";
    const btn=document.querySelector('[data-act="reveal"][data-id="'+id+'"]');
    if(btn){{btn.setAttribute("data-revealed","0");btn.textContent="Göster";}}
  }};
  window.__anvilShowStatus=(msg,isErr)=>{{
    const el=document.getElementById("pwStatusBanner");
    if(!el)return;
    el.classList.toggle("status-err",Boolean(isErr));
    if(msg&&String(msg).trim()){{el.textContent=String(msg);el.hidden=false;}}else{{el.textContent="";el.hidden=true;}}
  }};
  window.__anvilPasswordFeedback=(id,ok,message)=>{{
    if(ok){{
      const btn=document.querySelector('[data-act="copy"][data-id="'+id+'"]');
      if(btn){{
        btn.textContent="Kopyalandı (30 sn)";
        const prev=copyTimers.get(id);
        if(prev)clearTimeout(prev);
        copyTimers.set(id,setTimeout(()=>{{btn.textContent="Kopyala";copyTimers.delete(id);}},3000));
      }}
      if(message)window.__anvilShowStatus(message,false);
    }}else{{
      window.__anvilShowStatus(message||"Şifre işlemi başarısız oldu.",true);
    }}
  }};
  window.__anvilRevealPassword=(id,plain)=>{{
    const el=document.getElementById("pw-val-"+id);
    if(el)el.textContent=plain||"";
    const btn=document.querySelector('[data-act="reveal"][data-id="'+id+'"]');
    if(btn){{btn.setAttribute("data-revealed","1");btn.textContent="Gizle";}}
    const prev=revealTimers.get(id);
    if(prev)clearTimeout(prev);
    revealTimers.set(id,setTimeout(()=>maskPassword(id),15000));
  }};
  const matchesPwQuery=(haystack,rawQuery)=>{{
    const q=(rawQuery||"").trim();
    if(!q)return true;
    const h=String(haystack||"");
    return h.toLocaleLowerCase("tr-TR").includes(q.toLocaleLowerCase("tr-TR"))||h.toLowerCase().includes(q.toLowerCase());
  }};
  window.__anvilRemovePasswordRow=(id,remainingCount)=>{{
    const numId=Number(id);
    const rt=revealTimers.get(numId);if(rt){{clearTimeout(rt);revealTimers.delete(numId);}}
    const ct=copyTimers.get(numId);if(ct){{clearTimeout(ct);copyTimers.delete(numId);}}
    const list=document.getElementById("pwList");
    if(!list)return;
    const row=list.querySelector('.entry[data-id="'+String(id)+'"]');
    if(row)row.remove();
    const prevEmpty=list.querySelector(".empty-msg");
    if(prevEmpty)prevEmpty.remove();
    const loadedCount=list.querySelectorAll(".entry").length;
    const visibleCount=list.querySelectorAll(".entry:not([hidden])").length;
    const badge=document.getElementById("pwCountBadge");
    if(badge){{
      if(typeof remainingCount==="number"&&remainingCount>loadedCount){{
        badge.textContent=loadedCount+" / "+remainingCount;
        badge.hidden=false;
      }}else{{
        badge.hidden=true;
      }}
    }}
    if(loadedCount===0){{
      list.textContent="";
      const srEl=document.getElementById("pwSearch");
      const hasQuery=Boolean(srEl&&srEl.value.trim());
      const empty=document.createElement("div");empty.className="empty-msg";
      empty.textContent=(hasQuery&&typeof remainingCount==="number"&&remainingCount>0)?"Eşleşen kayıtlı şifre yok.":"Henüz kayıtlı şifre yok.";
      list.appendChild(empty);
    }}else if(visibleCount===0){{
      const empty=document.createElement("div");empty.className="empty-msg";
      empty.textContent="Eşleşen kayıtlı şifre yok.";
      list.appendChild(empty);
    }}
  }};
  window.__anvilPatchPasswords=(entries,totalCount)=>{{
    const prevY=window.scrollY||0;
    revealTimers.forEach((t)=>clearTimeout(t));revealTimers.clear();
    copyTimers.forEach((t)=>clearTimeout(t));copyTimers.clear();
    const list=document.getElementById("pwList");
    if(!list)return;
    list.textContent="";
    const items=Array.isArray(entries)?entries:[];
    const badge=document.getElementById("pwCountBadge");
    if(badge){{
      if(typeof totalCount==="number"&&totalCount>items.length){{
        badge.textContent=items.length+" / "+totalCount;
        badge.hidden=false;
      }}else{{
        badge.hidden=true;
      }}
    }}
    if(items.length===0){{
      const srEl=document.getElementById("pwSearch");
      const hasQuery=Boolean(srEl&&srEl.value.trim());
      const empty=document.createElement("div");empty.className="empty-msg";
      empty.textContent=hasQuery?"Eşleşen kayıtlı şifre yok.":"Henüz kayıtlı şifre yok.";
      list.appendChild(empty);
      return;
    }}
    const srEl=document.getElementById("pwSearch");
    const rawNeedle=srEl?srEl.value.trim():"";
    items.forEach((e)=>{{
      const id=String(e.id);
      const searchStr=(e.site_name||"")+" "+(e.host||"")+" "+(e.username||"");
      const displaySite=(e.site_name||"").trim()||e.host||"";
      const row=document.createElement("div");row.className="entry";
      row.setAttribute("data-id",id);
      row.setAttribute("data-search",searchStr);
      row.setAttribute("data-site",e.site_name||"");
      row.setAttribute("data-url",e.url||"");
      row.setAttribute("data-user",e.username||"");
      row.setAttribute("data-note",e.note||"");
      if(rawNeedle&&!matchesPwQuery(searchStr,rawNeedle))row.hidden=true;
      const grow=document.createElement("div");grow.className="grow";
      const navUrl=(typeof e.nav_url==="string"&&e.nav_url)?e.nav_url:resolvePasswordNavUrl(e.url,e.host);
      const title=document.createElement("div");title.className="entry-title";
      if(navUrl){{
        const linkBtn=document.createElement("button");linkBtn.type="button";linkBtn.className="pw-site-link";
        linkBtn.setAttribute("data-pw-open",navUrl);linkBtn.title=navUrl;linkBtn.textContent=displaySite;
        title.appendChild(linkBtn);
        title.appendChild(document.createTextNode(" "));
      }}else{{
        title.appendChild(document.createTextNode(displaySite+" "));
      }}
      const hostSpan=document.createElement("span");hostSpan.className="muted";hostSpan.textContent="("+(e.host||"")+")";
      title.appendChild(hostSpan);
      const sub=document.createElement("div");sub.className="entry-sub";sub.textContent=e.username||"";
      const rev=document.createElement("div");rev.className="pw-reveal mono";rev.id="pw-val-"+id;rev.textContent="••••••••";
      grow.appendChild(title);grow.appendChild(sub);grow.appendChild(rev);
      const acts=document.createElement("div");acts.className="row-inline";
      if(navUrl){{
        const goBtn=document.createElement("button");goBtn.type="button";goBtn.className="btn btn-sm";
        goBtn.setAttribute("data-pw-open",navUrl);goBtn.title=navUrl;goBtn.textContent="Siteye Git";
        acts.appendChild(goBtn);
      }}
      const mkBtn=(act,label,cls,dis)=>{{
        const b=document.createElement("button");b.type="button";b.className=cls;b.setAttribute("data-act",act);b.setAttribute("data-id",id);b.textContent=label;
        if(act==="reveal")b.setAttribute("data-revealed","0");
        if(dis)b.disabled=true;
        return b;
      }};
      acts.appendChild(mkBtn("reveal","Göster","btn btn-sm",false));
      acts.appendChild(mkBtn("copy","Kopyala","btn btn-sm",false));
      acts.appendChild(mkBtn("edit","Düzenle","btn btn-sm",IS_PRIVATE));
      acts.appendChild(mkBtn("delete","Sil","btn btn-sm btn-danger",IS_PRIVATE));
      row.appendChild(grow);row.appendChild(acts);
      list.appendChild(row);
    }});
    if(prevY>0){{window.scrollTo(0,prevY);requestAnimationFrame(()=>window.scrollTo(0,prevY));}}
  }};
  const af=document.getElementById("addPwForm"),tb=document.getElementById("toggleAddPwBtn"),cb=document.getElementById("cancelAddPwBtn"),ape=document.getElementById("addPwErr");
  if(tb&&af)tb.addEventListener("click",()=>{{af.hidden=!af.hidden;if(ape)ape.hidden=true;}});
  if(cb&&af)cb.addEventListener("click",()=>{{af.hidden=true;if(ape)ape.hidden=true;}});
  if(af)af.addEventListener("submit",(e)=>{{
    e.preventDefault();
    const url=normalizeHttp(document.getElementById("pwUrl").value);
    const pw=document.getElementById("pwPass").value;
    if(!url){{if(ape){{ape.textContent="Geçerli bir web adresi girin (örn: github.com veya https://example.com).";ape.hidden=false;}}return;}}
    if(!pw){{if(ape){{ape.textContent="Şifre alanı boş bırakılamaz.";ape.hidden=false;}}return;}}
    if(ape)ape.hidden=true;
    post({{
      type:"add_password",
      site_name:document.getElementById("pwSite").value.trim(),
      url,
      username:document.getElementById("pwUser").value.trim(),
      password:pw,
      note:document.getElementById("pwNote").value.trim(),
    }});
    af.reset();
    const pp=document.getElementById("pwPass"),pe=document.getElementById("pwEyeBtn");
    if(pp)pp.type="password";if(pe)pe.textContent="Göster";
    af.hidden=true;
  }});
  const sr=document.getElementById("pwSearch");
  let srTimer=null;
  const sendPwSearch=()=>{{
    if(!sr)return;
    post({{type:"search_passwords",query:sr.value.trim()}});
  }};
  if(sr){{
    sr.addEventListener("input",()=>{{
      const rawQ=sr.value.trim();
      const listEl=document.getElementById("pwList");
      if(listEl){{
        const prevEmpty=listEl.querySelector(".empty-msg");
        if(prevEmpty)prevEmpty.remove();
      }}
      document.querySelectorAll("#pwList .entry").forEach((el)=>{{
        el.hidden=Boolean(rawQ)&&!matchesPwQuery(el.getAttribute("data-search")||"",rawQ);
      }});
      if(srTimer)clearTimeout(srTimer);
      srTimer=setTimeout(sendPwSearch,250);
    }});
    sr.addEventListener("keydown",(e)=>{{
      if(e.key==="Enter"){{e.preventDefault();if(srTimer)clearTimeout(srTimer);sendPwSearch();}}
    }});
  }}
  const icAll=document.getElementById("importChromeAllPwBtn"),ic=document.getElementById("importCsvBtn"),ec=document.getElementById("exportCsvBtn");
  if(icAll)icAll.addEventListener("click",()=>post({{type:"import_chrome_all",profile_id:"__all__"}}));
  if(ic)ic.addEventListener("click",()=>post({{type:"import_passwords_csv"}}));
  if(ec)ec.addEventListener("click",()=>post({{type:"export_passwords_csv"}}));
  const ca=document.getElementById("clearAllPwBtn");
  if(ca)ca.addEventListener("click",()=>{{
    if(ca.disabled)return;
    if(ca.getAttribute("data-armed")==="1"){{
      post({{type:"clear_all_passwords"}});
      ca.setAttribute("data-armed","0");ca.textContent="Tüm Şifreleri Sil";
    }}else{{
      ca.setAttribute("data-armed","1");ca.textContent="Onayla: Tümünü Sil";
      setTimeout(()=>{{if(ca.getAttribute("data-armed")==="1"){{ca.setAttribute("data-armed","0");ca.textContent="Tüm Şifreleri Sil";}}}},5000);
    }}
  }});
  const list=document.getElementById("pwList");
  if(list)list.addEventListener("click",(e)=>{{
    const openEl=e.target.closest("[data-pw-open]");
    if(openEl&&!openEl.disabled){{
      const targetUrl=openEl.getAttribute("data-pw-open");
      if(targetUrl)post({{type:"open_password_site",url:targetUrl}});
      return;
    }}
    const btn=e.target.closest("[data-act]");
    if(!btn||btn.disabled)return;
    const id=Number(btn.getAttribute("data-id"));
    const act=btn.getAttribute("data-act");
    const entry=btn.closest(".entry");
    if(act==="reveal"){{
      if(btn.getAttribute("data-revealed")==="1"){{maskPassword(id);}}else{{post({{type:"reveal_password",id}});}}
      return;
    }}
    if(act==="copy"){{post({{type:"copy_password",id}});return;}}
    if(act==="delete"){{post({{type:"delete_password",id}});return;}}
    if(act==="edit"&&entry){{
      const ex=entry.querySelector(".edit-inline");if(ex){{ex.remove();return;}}
      const box=document.createElement("div");box.className="edit-inline form-grid";
      const mk=(ph,val,type)=>{{const i=document.createElement("input");i.className="inp";i.type=type||"text";i.placeholder=ph;i.value=val||"";return i;}};
      const si=mk("Site adı",entry.getAttribute("data-site"));
      const ui=mk("URL",entry.getAttribute("data-url"));
      const usi=mk("Kullanıcı",entry.getAttribute("data-user"));
      const pwWrap=document.createElement("div");pwWrap.className="pw-input-wrap";
      const pi=mk("Yeni şifre (değiştirmek için)","" ,"password");pi.classList.add("grow");
      const eyeB=document.createElement("button");eyeB.type="button";eyeB.className="btn btn-sm";eyeB.textContent="Göster";eyeB.setAttribute("aria-label","Şifreyi göster veya gizle");
      const genB=document.createElement("button");genB.type="button";genB.className="btn btn-sm";genB.textContent="Üret";genB.title="Güçlü rastgele şifre üret (20 karakter)";
      bindPasswordHelpers(pi,eyeB,genB);
      pwWrap.appendChild(pi);pwWrap.appendChild(eyeB);pwWrap.appendChild(genB);
      const ni=mk("Not",entry.getAttribute("data-note"));ni.classList.add("span-2");
      const errEl=document.createElement("div");errEl.className="form-err span-2";errEl.hidden=true;
      const acts=document.createElement("div");acts.className="row-inline end span-2";
      const cancel=document.createElement("button");cancel.type="button";cancel.className="btn btn-sm";cancel.textContent="Vazgeç";cancel.addEventListener("click",()=>box.remove());
      const save=document.createElement("button");save.type="button";save.className="btn btn-sm btn-primary";save.textContent="Kaydet";
      const submitEdit=()=>{{
        const nu=normalizeHttp(ui.value);
        if(!nu){{errEl.textContent="Geçerli bir web adresi girin (örn: github.com veya https://example.com).";errEl.hidden=false;return;}}
        errEl.hidden=true;
        post({{type:"update_password",id,site_name:si.value.trim(),url:nu,username:usi.value.trim(),password:pi.value||null,note:ni.value.trim()}});
        box.remove();
      }};
      const onKey=(ev)=>{{if(ev.key==="Enter"){{ev.preventDefault();submitEdit();}}else if(ev.key==="Escape"){{ev.preventDefault();box.remove();}}}};
      [si,ui,usi,pi,ni].forEach((el)=>el.addEventListener("keydown",onKey));
      save.addEventListener("click",submitEdit);
      acts.appendChild(cancel);acts.appendChild(save);
      box.appendChild(si);box.appendChild(ui);box.appendChild(usi);box.appendChild(pwWrap);box.appendChild(ni);box.appendChild(errEl);box.appendChild(acts);
      entry.appendChild(box);
      si.focus();
    }}
  }});
}})();
</script>
</body>
</html>
"##,
    );
    html
}

pub fn render_history_html(data: &HistoryPageData<'_>) -> String {
    let mut html = String::with_capacity(18 * 1024);
    write_page_head(
        &mut html,
        "AnvilBrowser — Geçmiş",
        data.theme,
        data.animation_speed,
        data.game_mode,
        INTERNAL_LIST_CSS,
    );
    let priv_banner = if data.is_private {
        r#"<div class="status-banner private-banner">Gizli pencerede kalıcı veri kaydı ve içe aktarma devre dışıdır.</div>"#
    } else {
        ""
    };
    let status = data
        .status_message
        .filter(|s| !s.trim().is_empty())
        .map(|s| format!(r#"<div class="status-banner">{}</div>"#, escape_html(s)))
        .unwrap_or_default();
    let hist_chk_attrs = if data.is_private { "disabled" } else { "checked" };
    let priv_dis = if data.is_private { " disabled" } else { "" };

    let _ = write!(
        html,
        r#"<div class="container">
  <header class="hdr">
    <div><h1>Geçmiş</h1><p class="sub">Ziyaret ettiğiniz sayfalar ve tarama verisi temizleme</p></div>
  </header>
  {priv_banner}
  {status}
  <section class="panel clear-panel">
    <div class="row-title">Tarama Verilerini Temizle</div>
    <div class="row-inline">
      <select id="clrRange" class="sel" aria-label="Zaman aralığı">
        <option value="1">Son 1 saat</option>
        <option value="24">Son 24 saat</option>
        <option value="168">Son 7 gün</option>
        <option value="672">Son 4 hafta</option>
        <option value="all" selected>Tüm zamanlar</option>
      </select>
      <label class="chk"><input type="checkbox" id="clrHistory" {hist_chk_attrs}> Geçmiş</label>
      <label class="chk"><input type="checkbox" id="clrCookies"> Çerezler</label>
      <label class="chk"><input type="checkbox" id="clrCache"> Önbellek</label>
      <button type="button" class="btn btn-danger" id="clearDataBtn" data-armed="0">Seçili Verileri Temizle</button>
    </div>
  </section>
  <div class="toolbar">
    <input id="histSearch" class="inp grow" type="search" placeholder="Başlık veya adres ara...">
  </div>
  <div class="panel list" id="histList">
"#
    );

    if data.entries.is_empty() {
        html.push_str(r#"    <div class="empty-msg">Tarama geçmişi boş.</div>"#);
    } else {
        let today_start_ms = local_today_start_epoch_ms();
        let mut cur_group: Option<&'static str> = None;
        for e in data.entries {
            let grp = classify_history_date_group(e.last_visited_ms, today_start_ms);
            if cur_group != Some(grp) {
                if cur_group.is_some() {
                    html.push_str("    </div>\n");
                }
                let _ = writeln!(
                    html,
                    r#"    <div class="hist-date-group" data-date-group="{grp}">
      <div class="hist-date-hdr">{grp}</div>"#
                );
                cur_group = Some(grp);
            }
            let esc_url = escape_html(&e.url);
            let esc_title = escape_html(if e.title.trim().is_empty() { &e.url } else { &e.title });
            let esc_domain = escape_html(&e.domain);
            let esc_time = escape_html(&e.last_visited_label);
            let domain_btns = if !e.domain.trim().is_empty() {
                format!(
                    r#"<button type="button" class="btn btn-sm" data-filter-domain="{esc_domain}" title="Siteyi Filtrele">Siteyi Filtrele</button><button type="button" class="btn btn-sm btn-danger" data-del-domain="{esc_domain}" title="Site Geçmişini Sil"{priv_dis}>Site Geçmişini Sil</button>"#
                )
            } else {
                String::new()
            };
            let _ = write!(
                html,
                r#"      <div class="entry" data-hist-id="{id}" data-hist-url="{esc_url}" data-hist-domain="{esc_domain}" data-search="{esc_title} {esc_domain} {esc_url}">
        <a class="grow entry-link" href="{esc_url}" data-nav="{esc_url}">
          <div class="entry-title">{esc_title}</div>
          <div class="entry-sub">{esc_domain} · {esc_time} · {count} ziyaret</div>
        </a>
        <div class="row-inline">
          {domain_btns}
          <button type="button" class="btn btn-sm btn-danger" data-del-url="{esc_url}" data-del-id="{id}" title="Sil"{priv_dis}>x</button>
        </div>
      </div>
"#,
                id = e.id,
                count = e.visit_count
            );
        }
        if cur_group.is_some() {
            html.push_str("    </div>\n");
        }
    }

    let is_priv_js = if data.is_private { "true" } else { "false" };
    let _ = write!(
        html,
        r##"  </div>
</div>
<script>
(function(){{
  const IS_PRIVATE={is_priv_js};
  const SCROLL_KEY="anvil_scroll_history";
  const saveScroll=()=>{{try{{sessionStorage.setItem(SCROLL_KEY,String(window.scrollY||0));}}catch(_){{}}}};
  const restoreScroll=()=>{{try{{const y=Number(sessionStorage.getItem(SCROLL_KEY)||0);if(y>0){{window.scrollTo(0,y);requestAnimationFrame(()=>window.scrollTo(0,y));}}}}catch(_){{}}}};
  window.addEventListener("scroll",saveScroll,{{passive:true}});
  if(document.readyState==="loading")document.addEventListener("DOMContentLoaded",restoreScroll);else restoreScroll();
  const post=(m)=>{{saveScroll();try{{window.chrome.webview.postMessage(JSON.stringify(m));}}catch(_){{}}}};
  const groupLabelForMs=(tsMs)=>{{
    const now=new Date();
    const todayStart=new Date(now.getFullYear(),now.getMonth(),now.getDate()).getTime();
    const d1=todayStart-86400000;
    const d7=todayStart-7*86400000;
    const v=Number(tsMs||0);
    if(v>=todayStart)return "Bugün";
    if(v>=d1)return "Dün";
    if(v>=d7)return "Son 7 Gün";
    return "Daha Eski";
  }};
  const pruneEmptyDateGroups=()=>{{
    const hl=document.getElementById("histList");
    if(!hl)return;
    hl.querySelectorAll(".hist-date-group").forEach((grp)=>{{
      if(!grp.querySelector(".entry"))grp.remove();
    }});
  }};
  const syncDateGroupVisibility=()=>{{
    const hl=document.getElementById("histList");
    if(!hl)return;
    hl.querySelectorAll(".hist-date-group").forEach((grp)=>{{
      const anyVisible=Array.from(grp.querySelectorAll(".entry")).some((el)=>!el.hidden);
      grp.hidden=!anyVisible;
    }});
  }};
  const ensureEmptyHistory=()=>{{
    const hl=document.getElementById("histList");
    if(!hl||hl.querySelector(".entry"))return;
    if(!hl.querySelector(".empty-msg")){{
      const m=document.createElement("div");m.className="empty-msg";m.textContent="Tarama geçmişi boş.";
      hl.appendChild(m);
    }}
  }};
  window.__anvilRemoveHistoryRow=(idOrUrl)=>{{
    const hl=document.getElementById("histList");
    if(!hl)return;
    let row=null;
    if(typeof idOrUrl==="number"&&isFinite(idOrUrl)){{
      row=hl.querySelector('.entry[data-hist-id="'+idOrUrl+'"]');
    }}else if(typeof idOrUrl==="string"&&idOrUrl){{
      row=Array.from(hl.querySelectorAll(".entry")).find((el)=>el.getAttribute("data-hist-url")===idOrUrl||el.getAttribute("data-hist-id")===idOrUrl)||null;
    }}
    if(row)row.remove();
    pruneEmptyDateGroups();
    ensureEmptyHistory();
  }};
  window.__anvilPatchHistory=(entries)=>{{
    const hl=document.getElementById("histList");
    if(!hl)return;
    const prevY=window.scrollY||0;
    hl.textContent="";
    const items=Array.isArray(entries)?entries:[];
    if(items.length===0){{
      const m=document.createElement("div");m.className="empty-msg";m.textContent="Eşleşen geçmiş kaydı bulunamadı.";
      hl.appendChild(m);
      return;
    }}
    let curGroupName=null;
    let curGroupEl=null;
    items.forEach((e)=>{{
      const id=String(e.id||0);
      const url=String(e.url||"");
      const title=(e.title&&String(e.title).trim())?String(e.title):url;
      const domain=String(e.domain||"");
      const time=String(e.last_visited_label||"");
      const count=Number(e.visit_count||1);
      const grpName=groupLabelForMs(e.last_visited_ms);
      if(grpName!==curGroupName){{
        curGroupName=grpName;
        curGroupEl=document.createElement("div");curGroupEl.className="hist-date-group";
        curGroupEl.setAttribute("data-date-group",grpName);
        const hdr=document.createElement("div");hdr.className="hist-date-hdr";hdr.textContent=grpName;
        curGroupEl.appendChild(hdr);
        hl.appendChild(curGroupEl);
      }}
      const row=document.createElement("div");row.className="entry";
      row.setAttribute("data-hist-id",id);
      row.setAttribute("data-hist-url",url);
      row.setAttribute("data-hist-domain",domain);
      row.setAttribute("data-search",title+" "+domain+" "+url);
      const a=document.createElement("a");a.className="grow entry-link";a.href=url;a.setAttribute("data-nav",url);
      const tEl=document.createElement("div");tEl.className="entry-title";tEl.textContent=title;
      const sEl=document.createElement("div");sEl.className="entry-sub";sEl.textContent=domain+" · "+time+" · "+count+" ziyaret";
      a.appendChild(tEl);a.appendChild(sEl);
      const acts=document.createElement("div");acts.className="row-inline";
      if(domain){{
        const fBtn=document.createElement("button");fBtn.type="button";fBtn.className="btn btn-sm";
        fBtn.setAttribute("data-filter-domain",domain);fBtn.title="Siteyi Filtrele";fBtn.textContent="Siteyi Filtrele";
        acts.appendChild(fBtn);
        const ddBtn=document.createElement("button");ddBtn.type="button";ddBtn.className="btn btn-sm btn-danger";
        ddBtn.setAttribute("data-del-domain",domain);ddBtn.title="Site Geçmişini Sil";ddBtn.textContent="Site Geçmişini Sil";
        if(IS_PRIVATE)ddBtn.disabled=true;
        acts.appendChild(ddBtn);
      }}
      const del=document.createElement("button");del.type="button";del.className="btn btn-sm btn-danger";
      del.setAttribute("data-del-url",url);del.setAttribute("data-del-id",id);del.title="Sil";del.textContent="x";
      if(IS_PRIVATE)del.disabled=true;
      acts.appendChild(del);
      row.appendChild(a);row.appendChild(acts);
      curGroupEl.appendChild(row);
    }});
    if(prevY>0)window.scrollTo(0,prevY);
  }};
  const sr=document.getElementById("histSearch");
  let histTimer=null;
  const sendHistSearch=()=>{{
    if(!sr)return;
    post({{type:"search_history",query:sr.value.trim()}});
  }};
  if(sr){{
    sr.addEventListener("input",()=>{{
      const n=sr.value.trim().toLocaleLowerCase("tr-TR");
      document.querySelectorAll("#histList .entry").forEach((el)=>{{
        el.hidden=Boolean(n)&&!(el.getAttribute("data-search")||"").toLocaleLowerCase("tr-TR").includes(n);
      }});
      syncDateGroupVisibility();
      if(histTimer)clearTimeout(histTimer);
      histTimer=setTimeout(sendHistSearch,250);
    }});
    sr.addEventListener("keydown",(e)=>{{
      if(e.key==="Enter"){{e.preventDefault();if(histTimer)clearTimeout(histTimer);sendHistSearch();}}
    }});
  }}
  const cd=document.getElementById("clearDataBtn");
  if(cd)cd.addEventListener("click",()=>{{
    const history=document.getElementById("clrHistory").checked;
    const cookies=document.getElementById("clrCookies").checked;
    const cache=document.getElementById("clrCache").checked;
    const rangeSel=document.getElementById("clrRange");
    const rangeVal=rangeSel?rangeSel.value:"all";
    const range_hours=rangeVal==="all"?null:Number(rangeVal);
    if(!(history||cookies||cache))return;
    if(cd.getAttribute("data-armed")==="1"){{
      cd.setAttribute("data-armed","0");cd.textContent="Seçili Verileri Temizle";
      post({{type:"clear_browsing_data",history,cookies,cache,range_hours}});
    }}else{{
      cd.setAttribute("data-armed","1");cd.textContent="Emin misiniz?";
      setTimeout(()=>{{if(cd.getAttribute("data-armed")==="1"){{cd.setAttribute("data-armed","0");cd.textContent="Seçili Verileri Temizle";}}}},4000);
    }}
  }});
  const hl=document.getElementById("histList");
  if(hl){{
    hl.addEventListener("click",(e)=>{{
      const filt=e.target.closest("[data-filter-domain]");
      if(filt){{
        const dom=filt.getAttribute("data-filter-domain")||"";
        if(sr&&dom){{
          sr.value=dom;
          sr.focus();
          if(histTimer)clearTimeout(histTimer);
          sendHistSearch();
        }}
        return;
      }}
      const delDom=e.target.closest("[data-del-domain]");
      if(delDom){{
        if(!delDom.disabled){{
          const dom=delDom.getAttribute("data-del-domain")||"";
          if(dom){{
            const qNow=sr?sr.value.trim():"";
            post({{type:"delete_history_domain",domain:dom,query:qNow}});
          }}
        }}
        return;
      }}
      const del=e.target.closest("[data-del-url]");
      if(del){{
        if(!del.disabled){{
          const rawId=Number(del.getAttribute("data-del-id"));
          const id=isFinite(rawId)&&rawId>0?rawId:null;
          post({{type:"delete_history_item",url:del.getAttribute("data-del-url"),id}});
        }}
        return;
      }}
      const a=e.target.closest("[data-nav]");
      if(a){{e.preventDefault();post({{type:(e.ctrlKey||e.metaKey)?"open_new_tab":"navigate",url:a.getAttribute("data-nav")}});}}
    }});
    hl.addEventListener("auxclick",(e)=>{{
      if(e.button!==1)return;
      const a=e.target.closest("[data-nav]");
      if(a){{e.preventDefault();post({{type:"open_new_tab",url:a.getAttribute("data-nav")}});}}
    }});
  }}
}})();
</script>
</body>
</html>
"##,
    );
    html
}

/// Formats a byte count adaptively in B / KB / MB / GB units for `anvil://downloads`.
pub fn format_download_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn render_downloads_html(data: &DownloadsPageData<'_>) -> String {
    let mut html = String::with_capacity(18 * 1024);
    write_page_head(
        &mut html,
        "AnvilBrowser — İndirmeler",
        data.theme,
        data.animation_speed,
        data.game_mode,
        INTERNAL_LIST_CSS,
    );
    let priv_banner = if data.is_private {
        r#"<div class="status-banner private-banner">Gizli pencerede kalıcı veri kaydı ve içe aktarma devre dışıdır.</div>"#
    } else {
        ""
    };
    let status = data
        .status_message
        .filter(|s| !s.trim().is_empty())
        .map(|s| format!(r#"<div class="status-banner">{}</div>"#, escape_html(s)))
        .unwrap_or_default();
    let priv_dis = if data.is_private { " disabled" } else { "" };

    let _ = write!(
        html,
        r#"<div class="container">
  <header class="hdr">
    <div><h1>İndirmeler</h1><p class="sub">Etkin ve tamamlanan dosya indirmeleri</p></div>
    <button type="button" class="btn btn-danger" id="clearDlBtn" data-armed="0"{priv_dis}>Listeyi Temizle</button>
  </header>
  {priv_banner}
  {status}
  <div class="toolbar">
    <input id="dlSearch" class="inp grow" type="search" placeholder="Dosya adı ara...">
    <div class="filter-chips" id="dlFilters" role="tablist" aria-label="İndirme durumu filtresi">
      <button type="button" class="filter-chip active" data-dl-filter="all" aria-pressed="true">Tümü</button>
      <button type="button" class="filter-chip" data-dl-filter="active" aria-pressed="false">Aktif</button>
      <button type="button" class="filter-chip" data-dl-filter="completed" aria-pressed="false">Tamamlanan</button>
      <button type="button" class="filter-chip" data-dl-filter="interrupted" aria-pressed="false">Kesintili</button>
    </div>
  </div>
  <div class="panel list" id="dlList">
"#
    );

    if data.entries.is_empty() {
        html.push_str(r#"    <div class="empty-msg">Henüz indirilen dosya yok.</div>"#);
    } else {
        for d in data.entries {
            let esc_name = escape_html(&d.filename);
            let esc_dest = escape_html(&d.dest_path);
            let esc_time = escape_html(&d.created_label);
            let pct = d.progress_percent.map(|p| p.min(100));
            let is_active_dl = d.status == "in_progress" || d.status == "paused";
            let size_label = match d.total_bytes {
                Some(total) if total > 0 && is_active_dl => {
                    format!(
                        "{} / {}",
                        format_download_bytes(d.bytes_received),
                        format_download_bytes(total)
                    )
                }
                Some(total) if total > 0 && d.bytes_received == 0 => {
                    format_download_bytes(total)
                }
                _ => format_download_bytes(d.bytes_received),
            };
            let filter_group = match d.status.as_str() {
                "in_progress" | "paused" => "active",
                "completed" => "completed",
                _ => "interrupted",
            };
            let status_tr = match d.status.as_str() {
                "in_progress" => "İndiriliyor",
                "paused" => "Duraklatıldı",
                "completed" => "Tamamlandı",
                "interrupted" => "Kesildi",
                other => other,
            };
            let esc_status = escape_html(status_tr);
            let _ = write!(
                html,
                r#"    <div class="entry" data-dl-id="{id}" data-dl-name="{esc_name}" data-dl-status="{filter_group}">
      <div class="grow">
        <div class="entry-title">{esc_name} <span class="pill-badge">{esc_status}</span></div>
        <div class="entry-sub mono">{esc_dest}</div>
        <div class="entry-sub"><span class="dl-size">{size_label}</span> · {esc_time}</div>
"#,
                id = d.id
            );
            if is_active_dl {
                let width_pct = pct.unwrap_or(0);
                let _ = writeln!(
                    html,
                    r#"        <div class="progress-track"><div class="progress-fill" style="width:{width_pct}%"></div></div>"#
                );
            }
            html.push_str(r#"      </div><div class="row-inline">"#);
            match d.status.as_str() {
                "in_progress" => {
                    let _ = write!(
                        html,
                        r#"<button type="button" class="btn btn-sm" data-dl-act="pause_download" data-id="{id}">Duraklat</button><button type="button" class="btn btn-sm btn-danger" data-dl-act="cancel_download" data-id="{id}">İptal</button>"#,
                        id = d.id
                    );
                }
                "paused" => {
                    let _ = write!(
                        html,
                        r#"<button type="button" class="btn btn-sm btn-primary" data-dl-act="resume_download" data-id="{id}">Devam Et</button><button type="button" class="btn btn-sm btn-danger" data-dl-act="cancel_download" data-id="{id}">İptal</button>"#,
                        id = d.id
                    );
                }
                "completed" => {
                    let _ = write!(
                        html,
                        r#"<button type="button" class="btn btn-sm btn-primary" data-dl-act="open_download" data-id="{id}">Aç</button><button type="button" class="btn btn-sm" data-dl-act="reveal_download" data-id="{id}">Klasörde Göster</button><button type="button" class="btn btn-sm btn-danger" data-dl-act="delete_download" data-id="{id}"{priv_dis}>Sil</button>"#,
                        id = d.id
                    );
                }
                _ => {
                    let _ = write!(
                        html,
                        r#"<button type="button" class="btn btn-sm btn-danger" data-dl-act="delete_download" data-id="{id}"{priv_dis}>Sil</button>"#,
                        id = d.id
                    );
                }
            }
            html.push_str("</div></div>\n");
        }
        html.push_str(r#"    <div class="empty-msg" id="dlFilterEmpty" hidden>Filtreyle eşleşen indirme yok.</div>"#);
    }

    html.push_str(
        r##"  </div>
</div>
<script>
(function(){
  const SCROLL_KEY="anvil_scroll_downloads";
  const saveScroll=()=>{try{sessionStorage.setItem(SCROLL_KEY,String(window.scrollY||0));}catch(_){}};
  const restoreScroll=()=>{try{const y=Number(sessionStorage.getItem(SCROLL_KEY)||0);if(y>0){window.scrollTo(0,y);requestAnimationFrame(()=>window.scrollTo(0,y));}}catch(_){}};
  window.addEventListener("scroll",saveScroll,{passive:true});
  if(document.readyState==="loading")document.addEventListener("DOMContentLoaded",restoreScroll);else restoreScroll();
  const post=(m)=>{saveScroll();try{window.chrome.webview.postMessage(JSON.stringify(m));}catch(_){}};
  const fmtBytes=(n)=>{
    const b=Math.max(0,Number(n||0));
    if(b>=1073741824)return (b/1073741824).toFixed(2)+" GB";
    if(b>=1048576)return (b/1048576).toFixed(1)+" MB";
    if(b>=1024)return (b/1024).toFixed(1)+" KB";
    return Math.round(b)+" B";
  };
  let activeFilter="all";
  const sr=document.getElementById("dlSearch");
  const applyDlFilter=()=>{
    const q=(sr?sr.value:"").trim().toLocaleLowerCase("tr-TR");
    let visible=0;
    document.querySelectorAll("#dlList .entry").forEach((el)=>{
      const name=(el.getAttribute("data-dl-name")||"").toLocaleLowerCase("tr-TR");
      const st=el.getAttribute("data-dl-status")||"";
      const okName=!q||name.includes(q);
      const okStatus=activeFilter==="all"||st===activeFilter;
      el.hidden=!(okName&&okStatus);
      if(!el.hidden)visible++;
    });
    const empty=document.getElementById("dlFilterEmpty");
    if(empty)empty.hidden=visible>0;
  };
  if(sr)sr.addEventListener("input",applyDlFilter);
  const fl=document.getElementById("dlFilters");
  if(fl)fl.addEventListener("click",(e)=>{
    const b=e.target.closest("[data-dl-filter]");
    if(!b)return;
    activeFilter=b.getAttribute("data-dl-filter")||"all";
    fl.querySelectorAll("[data-dl-filter]").forEach((btn)=>{
      const on=btn===b;
      btn.classList.toggle("active",on);
      btn.setAttribute("aria-pressed",on?"true":"false");
    });
    applyDlFilter();
  });
  window.__anvilUpdateDownloadProgress=(id,pct,receivedBytes,totalBytes)=>{
    const row=document.querySelector('.entry[data-dl-id="'+id+'"]');
    if(!row)return;
    const fill=row.querySelector('.progress-fill');
    if(fill&&typeof pct==="number"&&isFinite(pct)){
      fill.style.width=Math.max(0,Math.min(100,pct))+"%";
    }
    const sizeEl=row.querySelector('.dl-size');
    if(sizeEl){
      const recv=fmtBytes(receivedBytes);
      const tot=Number(totalBytes||0);
      sizeEl.textContent=tot>0?(recv+" / "+fmtBytes(tot)):recv;
    }
  };
  const cl=document.getElementById("clearDlBtn");
  if(cl)cl.addEventListener("click",()=>{
    if(cl.disabled)return;
    if(cl.getAttribute("data-armed")==="1"){
      cl.setAttribute("data-armed","0");cl.textContent="Listeyi Temizle";
      post({type:"clear_downloads"});
    }else{
      cl.setAttribute("data-armed","1");cl.textContent="Emin misiniz?";
      setTimeout(()=>{if(cl.getAttribute("data-armed")==="1"){cl.setAttribute("data-armed","0");cl.textContent="Listeyi Temizle";}},4000);
    }
  });
  const dl=document.getElementById("dlList");
  if(dl)dl.addEventListener("click",(e)=>{
    const b=e.target.closest("[data-dl-act]");
    if(b&&!b.disabled)post({type:b.getAttribute("data-dl-act"),id:Number(b.getAttribute("data-id"))});
  });
})();
</script>
</body>
</html>
"##,
    );
    html
}

pub fn render_crash_html(theme: &ThemeTokens, crashed_url: &str, reason: &str) -> String {
    render_crash_html_with_options(theme, crashed_url, reason, AnimationSpeed::Normal, false)
}

pub fn render_crash_html_with_anim(
    theme: &ThemeTokens,
    crashed_url: &str,
    reason: &str,
    animation_speed: AnimationSpeed,
) -> String {
    render_crash_html_with_options(theme, crashed_url, reason, animation_speed, false)
}

pub fn render_crash_html_with_options(
    theme: &ThemeTokens,
    crashed_url: &str,
    reason: &str,
    animation_speed: AnimationSpeed,
    game_mode: bool,
) -> String {
    let mut html = String::with_capacity(6 * 1024);
    write_page_head(
        &mut html,
        "AnvilBrowser — Sekme Hata Verdi",
        theme,
        animation_speed,
        game_mode,
        CRASH_CSS,
    );
    let esc_url = escape_html(crashed_url);
    let esc_reason = escape_html(if reason.trim().is_empty() {
        "Render süreci beklenmedik şekilde sonlandı."
    } else {
        reason.trim()
    });
    let _ = write!(
        html,
        r#"<div class="crash-wrap">
  <div class="crash-card">
    <div class="crash-ico" aria-hidden="true">
      <svg width="30" height="30" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="12" y1="8" x2="12" y2="12"/><line x1="12" y1="16" x2="12.01" y2="16"/></svg>
    </div>
    <h1>Bu sekme beklenmedik şekilde durduruldu</h1>
    <p class="sub">{esc_reason}</p>
    <div class="crash-url mono">{esc_url}</div>
    <div class="row-inline">
      <button type="button" class="btn btn-primary" id="reloadTabBtn">Sekmeyi Yenile</button>
      <button type="button" class="btn" id="goHomeBtn">Anasayfaya Dön</button>
    </div>
  </div>
</div>
<script>
(function(){{
  const post=(m)=>{{try{{window.chrome.webview.postMessage(JSON.stringify(m));}}catch(_){{}}}};
  document.getElementById("reloadTabBtn").addEventListener("click",()=>post({{type:"reload_tab"}}));
  document.getElementById("goHomeBtn").addEventListener("click",()=>post({{type:"go_home"}}));
}})();
</script>
</body>
</html>
"#
    );
    html
}

fn write_toggle_row(html: &mut String, key: &str, title: &str, sub: &str, on: bool) {
    write_toggle_row_ex(html, key, title, sub, on, false);
}

fn write_toggle_row_ex(
    html: &mut String,
    key: &str,
    title: &str,
    sub: &str,
    on: bool,
    disabled: bool,
) {
    let effective_on = on && !disabled;
    let checked = if effective_on { "true" } else { "false" };
    let cls = if effective_on { "toggle on" } else { "toggle" };
    let dis_attr = if disabled { " disabled" } else { "" };
    let _ = write!(
        html,
        r#"      <div class="row">
        <div class="row-meta"><div class="row-title">{}</div><div class="row-sub">{}</div></div>
        <button type="button" class="{cls}" role="switch" aria-checked="{checked}" data-toggle="{key}"{dis_attr}><span class="knob"></span></button>
      </div>
"#,
        escape_html(title),
        escape_html(sub),
    );
}

fn write_page_head(
    html: &mut String,
    title: &str,
    theme: &ThemeTokens,
    animation_speed: AnimationSpeed,
    game_mode: bool,
    extra_css: &str,
) {
    let effective_anim = if game_mode {
        AnimationSpeed::Off
    } else {
        animation_speed
    };
    let anim_scale = effective_anim.duration_scale();
    let scale = if anim_scale.is_finite() {
        anim_scale.max(0.0)
    } else {
        1.0
    };
    let body_classes = build_page_body_class(theme.id, scale <= 0.001, game_mode);
    let body_cls = format!(r#" class="{body_classes}""#);
    let theme_signature_css = render_internal_theme_signature_css(theme.id);
    let color_scheme = if theme.is_dark { "dark" } else { "light" };
    let bg_base = theme_base_bg_hex(theme);
    let surface = color_to_css(theme.surface);
    let fg = color_to_css(theme.fg);
    let muted = color_to_css(theme.muted_fg);
    let border = color_to_css(theme.border);
    let input_bg = color_to_css(theme.input_bg);
    let hover = color_to_css(theme.hover);
    let accent = color_to_css(theme.accent);
    let accent_fg = color_to_css(theme.accent_fg());
    let accent_soft = color_to_css(theme.accent_soft);
    let accent_border = color_to_css(theme.accent_border);
    let spec_top = color_to_css(theme.specular_top());
    let glow_a = color_to_css(theme.ambient_glow());
    let glow_b = color_to_css(theme.secondary_glow());
    let (danger_fg, danger_border) = theme_danger_colors(theme);
    let private_border = if theme.is_dark {
        "rgba(167,139,250,.55)"
    } else {
        "rgba(109,40,217,.45)"
    };
    let private_bg = if theme.is_dark {
        "rgba(139,92,246,.16)"
    } else {
        "rgba(124,58,237,.10)"
    };
    let backdrop_opacity = if theme.is_swiss() { "0" } else { "1" };
    let glass_blur = if theme.is_swiss() {
        "none"
    } else {
        "blur(24px) saturate(160%)"
    };
    let card_radius = if theme.is_swiss() {
        theme.ctrl_radius.max(0.0)
    } else {
        theme.canvas_radius.clamp(12.0, 18.0)
    };
    let spec_shadow = if theme.is_swiss() {
        "none"
    } else {
        "inset 0 1px 0 var(--spec-top)"
    };
    let esc_title = escape_html(title);

    let _ = write!(
        html,
        r#"<!DOCTYPE html>
<html lang="tr">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="{INTERNAL_PAGE_CSP}">
<title>{esc_title}</title>
<style>
:root{{color-scheme:{color_scheme};--anim-scale:{scale:.2};--bg-base:{bg_base};--surface:{surface};--fg:{fg};--muted:{muted};--border:{border};--input-bg:{input_bg};--hover:{hover};--accent:{accent};--accent-fg:{accent_fg};--accent-soft:{accent_soft};--accent-border:{accent_border};--danger-fg:{danger_fg};--danger-border:{danger_border};--private-border:{private_border};--private-bg:{private_bg};--spec-top:{spec_top};--glow-a:{glow_a};--glow-b:{glow_b};--backdrop-op:{backdrop_opacity};--glass-blur:{glass_blur};--spec-shadow:{spec_shadow};--card-r:{card_radius}px;--ctrl-r:{ctrl_r}px;}}
*{{box-sizing:border-box;margin:0;padding:0;}}
::-webkit-scrollbar{{width:8px;height:8px;}}
::-webkit-scrollbar-track{{background:transparent;}}
::-webkit-scrollbar-thumb{{background:var(--border);border-radius:999px;border:2px solid transparent;background-clip:content-box;}}
::-webkit-scrollbar-thumb:hover{{background:var(--accent-border);border:2px solid transparent;background-clip:content-box;}}
html{{min-height:100%;background:var(--bg-base);}}
body{{min-height:100vh;color:var(--fg);font-family:"Segoe UI Variable","Segoe UI",system-ui,-apple-system,sans-serif;-webkit-font-smoothing:antialiased;background:transparent;}}
body.anim-off *,body.anim-off *::before,body.anim-off *::after{{animation-duration:.01ms!important;animation-delay:0ms!important;animation-iteration-count:1!important;transition-duration:.01ms!important;scroll-behavior:auto!important;}}
body.game-mode *,body.game-mode *::before,body.game-mode *::after{{backdrop-filter:none!important;-webkit-backdrop-filter:none!important;}}
@keyframes anvilPanelIn{{from{{opacity:0;transform:translateY(12px) scale(.985);}}to{{opacity:1;transform:translateY(0) scale(1);}}}}
.backdrop{{position:fixed;inset:0;pointer-events:none;z-index:0;opacity:var(--backdrop-op);background:radial-gradient(960px 460px at 50% -140px,var(--glow-a),transparent 72%),radial-gradient(760px 420px at 88% 12%,var(--glow-b),transparent 74%),radial-gradient(640px 360px at 10% 88%,var(--glow-b),transparent 76%);}}
button,input,select,textarea{{font:inherit;color:inherit;}}
select option,select optgroup{{background-color:var(--bg-base);color:var(--fg);}}
.mono{{font-family:"JetBrains Mono","Consolas",monospace;}}
.muted{{color:var(--muted);font-size:12px;}}
.grow{{flex:1;min-width:0;}}
.end{{justify-content:flex-end;}}
.row-inline{{display:flex;align-items:center;gap:8px;flex-wrap:wrap;}}
.stack-end{{display:flex;flex-direction:column;align-items:flex-end;gap:4px;}}
.form-err{{font-size:11.5px;color:var(--danger-fg);}}
.form-err[hidden]{{display:none;}}
.btn{{display:inline-flex;align-items:center;justify-content:center;gap:6px;padding:7px 13px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--surface);box-shadow:var(--spec-shadow);font-size:12.5px;font-weight:500;cursor:pointer;transition:border-color calc(150ms * var(--anim-scale)) ease,background calc(150ms * var(--anim-scale)) ease,transform calc(160ms * var(--anim-scale)) cubic-bezier(.34,1.56,.64,1);}}
.btn:hover:not(:disabled){{border-color:var(--accent-border);background:var(--hover);transform:translateY(-1px);}}
.btn:active:not(:disabled){{transform:scale(.965);}}
.btn:disabled{{opacity:.55;cursor:not-allowed;}}
.btn-sm{{padding:4px 9px;font-size:11.5px;}}
.btn-primary{{background:var(--accent);border-color:var(--accent);color:var(--accent-fg);font-weight:600;}}
.btn-primary:hover:not(:disabled){{filter:brightness(.94);background:var(--accent);}}
.btn-danger{{border-color:var(--danger-border);color:var(--danger-fg);background:rgba(239,68,68,.09);}}
.btn-danger:hover:not(:disabled){{background:rgba(239,68,68,.18);border-color:var(--danger-fg);}}
.btn:focus-visible,.seg-btn:focus-visible,.toggle:focus-visible,.theme-card:focus-visible,.nav-item:focus-visible,.nav-link-btn:focus-visible,.chip-x:focus-visible,.entry-link:focus-visible,.filter-chip:focus-visible{{outline:2px solid var(--accent);outline-offset:2px;}}
.inp,.sel,.textarea,.search-box{{padding:7px 10px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--input-bg);font-size:12.5px;outline:none;transition:border-color calc(150ms * var(--anim-scale)) ease,box-shadow calc(160ms * var(--anim-scale)) ease;}}
.inp:focus,.sel:focus,.textarea:focus,.search-box:focus{{border-color:var(--accent);box-shadow:0 0 0 2px var(--accent-soft);}}
.sel{{max-width:380px;cursor:pointer;}}
.sel:disabled{{opacity:.55;cursor:not-allowed;}}
.inp-sm{{min-width:140px;}}
.textarea{{width:100%;resize:vertical;font-family:"JetBrains Mono","Consolas",monospace;font-size:12px;}}
.panel{{position:relative;z-index:1;border:1px solid var(--border);border-radius:var(--card-r);background:var(--surface);backdrop-filter:var(--glass-blur);-webkit-backdrop-filter:var(--glass-blur);box-shadow:var(--spec-shadow);padding:18px;display:flex;flex-direction:column;gap:14px;animation:anvilPanelIn calc(300ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1) backwards;}}
.pill-badge{{padding:2px 8px;border-radius:999px;background:var(--accent-soft);border:1px solid var(--accent-border);font-size:11px;font-weight:600;}}
.default-ok-badge{{background:rgba(16,185,129,.16);border-color:rgba(16,185,129,.48);color:var(--fg);}}
.progress-track{{width:100%;height:6px;border-radius:999px;background:var(--input-bg);overflow:hidden;border:1px solid var(--border);margin-top:6px;}}
.progress-fill{{height:100%;background:var(--accent);transition:width calc(200ms * var(--anim-scale)) ease;}}
.status-banner{{padding:10px 14px;border-radius:var(--ctrl-r);border:1px solid var(--accent-border);background:var(--accent-soft);font-size:12.5px;animation:anvilPanelIn calc(240ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1) backwards;}}
.status-banner[hidden]{{display:none;}}
.status-banner.status-err{{border-color:var(--danger-border);background:rgba(239,68,68,.10);color:var(--danger-fg);}}
.private-banner{{border-color:var(--private-border);background:var(--private-bg);color:var(--fg);font-weight:500;}}
.pw-input-wrap{{display:flex;align-items:center;gap:6px;}}
.row[hidden],.notes-box[hidden],.row-sub[hidden],.mono-pill[hidden]{{display:none;}}
.empty-msg{{padding:28px;text-align:center;color:var(--muted);font-size:13px;}}
@media(prefers-reduced-motion:reduce){{*,*::before,*::after{{animation-duration:.01ms!important;animation-iteration-count:1!important;transition-duration:.01ms!important;scroll-behavior:auto!important;}}}}
{extra_css}
{theme_signature_css}
</style>
</head>
<body{body_cls}>
<div class="backdrop" aria-hidden="true"></div>
"#,
        ctrl_r = theme.ctrl_radius.max(0.0),
    );
}

const SETTINGS_CSS: &str = r#"
.shell{position:relative;z-index:1;max-width:1120px;margin:0 auto;padding:24px;display:grid;grid-template-columns:230px 1fr;gap:22px;}
.nav{position:sticky;top:24px;height:fit-content;border:1px solid var(--border);border-radius:var(--card-r);background:var(--surface);backdrop-filter:var(--glass-blur);-webkit-backdrop-filter:var(--glass-blur);box-shadow:var(--spec-shadow);padding:16px;display:flex;flex-direction:column;gap:12px;}
.nav-brand{display:flex;align-items:center;gap:9px;font-weight:600;font-size:15px;}
.search-box{width:100%;padding:7px 10px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--input-bg);font-size:12.5px;outline:none;}
.nav-links{display:flex;flex-direction:column;gap:4px;}
.nav-item{padding:7px 10px;border-radius:var(--ctrl-r);text-decoration:none;color:var(--muted);font-size:13px;font-weight:500;border:1px solid transparent;}
.nav-item:hover,.nav-item.active{background:var(--accent-soft);color:var(--fg);border:1px solid var(--accent-border);}
.nav-footer{border-top:1px solid var(--border);padding-top:10px;display:flex;flex-direction:column;gap:4px;}
.nav-link-btn{text-align:left;padding:6px 10px;border:none;border-radius:var(--ctrl-r);background:transparent;color:var(--muted);cursor:pointer;font-size:12px;}
.nav-link-btn:hover{background:var(--hover);color:var(--fg);}
.content{display:flex;flex-direction:column;gap:18px;min-width:0;}
.content .panel:nth-child(2){animation-delay:calc(30ms * var(--anim-scale));}
.content .panel:nth-child(3){animation-delay:calc(60ms * var(--anim-scale));}
.content .panel:nth-child(4){animation-delay:calc(90ms * var(--anim-scale));}
.content .panel:nth-child(5){animation-delay:calc(120ms * var(--anim-scale));}
.content .panel:nth-child(6){animation-delay:calc(150ms * var(--anim-scale));}
.content .panel:nth-child(7){animation-delay:calc(180ms * var(--anim-scale));}
.panel h2{font-size:16px;font-weight:600;letter-spacing:-0.015em;padding-bottom:6px;border-bottom:1px solid var(--border);}
.panel[hidden]{display:none;}
.row{display:flex;align-items:center;justify-content:space-between;gap:16px;flex-wrap:wrap;}
.row-meta{display:flex;flex-direction:column;gap:2px;min-width:200px;flex:1;}
.row-title{font-size:13.5px;font-weight:600;}
.row-sub{font-size:12px;color:var(--muted);}
.stack{display:flex;flex-direction:column;gap:8px;}
.theme-group{display:flex;flex-direction:column;gap:8px;}
.theme-group-title{font-size:11.5px;font-weight:700;letter-spacing:0.06em;text-transform:uppercase;color:var(--muted);}
.theme-grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(175px,1fr));gap:10px;}
.theme-card{padding:11px;border-radius:var(--card-r);border:1px solid var(--border);background:var(--input-bg);cursor:pointer;display:flex;flex-direction:column;gap:8px;text-align:left;transition:border-color calc(160ms * var(--anim-scale)) ease,background calc(160ms * var(--anim-scale)) ease,transform calc(200ms * var(--anim-scale)) cubic-bezier(.34,1.56,.64,1),box-shadow calc(180ms * var(--anim-scale)) ease;}
.theme-card:hover{border-color:var(--accent-border);background:var(--hover);transform:translateY(-2px);}
.theme-card:active{transform:scale(.975);}
.shortcut-list{display:flex;flex-direction:column;gap:14px;}
.shortcut-group{display:flex;flex-direction:column;gap:6px;}
.shortcut-group[hidden]{display:none;}
.shortcut-cat{font-size:11.5px;font-weight:700;letter-spacing:0.06em;text-transform:uppercase;color:var(--muted);padding-top:4px;}
.shortcut-row{display:flex;align-items:center;justify-content:space-between;gap:12px;padding:7px 10px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--input-bg);font-size:12.5px;}
.shortcut-row[hidden]{display:none;}
.kbd{font-family:"JetBrains Mono","Consolas",monospace;font-size:11.5px;font-weight:600;padding:2px 8px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--surface);color:var(--fg);white-space:nowrap;}
.theme-card.active{border-color:var(--accent);box-shadow:0 0 0 2px var(--accent-soft);transform:translateY(-1px);}
.theme-card-top{display:flex;align-items:center;justify-content:space-between;gap:6px;}
.theme-code{padding:1px 6px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--surface);color:var(--fg);font-family:"JetBrains Mono","Consolas",monospace;font-size:10.5px;font-weight:700;}
.theme-card.active .theme-code{background:var(--accent);border-color:var(--accent);color:var(--accent-fg);}
.theme-mode{font-size:10.5px;color:var(--muted);font-weight:500;}
.swatches{display:flex;gap:4px;height:20px;}
.swatches span{flex:1;border-radius:calc(var(--ctrl-r) * 0.75);border:1px solid rgba(128,128,128,.25);}
.theme-name{font-size:12px;font-weight:600;line-height:1.25;}
.seg{display:inline-flex;border:1px solid var(--border);border-radius:var(--ctrl-r);overflow:hidden;background:var(--input-bg);}
.seg-btn{padding:6px 12px;border:none;background:transparent;color:var(--muted);cursor:pointer;font-size:12px;font-weight:500;transition:background calc(150ms * var(--anim-scale)) ease,color calc(150ms * var(--anim-scale)) ease,transform calc(140ms * var(--anim-scale)) cubic-bezier(.34,1.56,.64,1);}
.seg-btn:hover{color:var(--fg);background:var(--hover);}
.seg-btn:active{transform:scale(.95);}
.seg-btn.active{background:var(--accent-soft);color:var(--fg);font-weight:600;}
.toggle{width:42px;height:24px;border-radius:999px;border:1px solid var(--border);background:var(--input-bg);padding:2px;cursor:pointer;display:flex;align-items:center;transition:background calc(180ms * var(--anim-scale)) ease,border-color calc(180ms * var(--anim-scale)) ease;}
.toggle:disabled{opacity:.5;cursor:not-allowed;}
.toggle.on{background:var(--accent);border-color:var(--accent);}
.knob{width:18px;height:18px;border-radius:999px;background:var(--muted);box-shadow:0 1px 3px rgba(0,0,0,.22);transform:translateX(0);transition:transform calc(210ms * var(--anim-scale)) cubic-bezier(.34,1.56,.64,1),background calc(160ms * var(--anim-scale)) ease;}
.toggle.on .knob{transform:translateX(18px);background:var(--accent-fg);}
.mono-pill{padding:3px 9px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--input-bg);font-size:12px;font-family:"JetBrains Mono","Consolas",monospace;}
.list{display:flex;flex-direction:column;gap:8px;}
.list-row{display:flex;align-items:center;gap:8px;padding:8px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--input-bg);flex-wrap:wrap;}
.chips{display:flex;gap:6px;flex-wrap:wrap;}
.chip{display:inline-flex;align-items:center;gap:6px;padding:3px 9px;border-radius:999px;border:1px solid var(--border);background:var(--input-bg);font-size:12px;}
.chip-x{border:none;background:transparent;cursor:pointer;color:var(--muted);font-weight:700;}
.notes-box{padding:10px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--input-bg);font-size:12px;white-space:pre-wrap;color:var(--muted);}
@media(max-width:780px){.shell{grid-template-columns:1fr;}.nav{position:static;}}
"#;

const INTERNAL_LIST_CSS: &str = r#"
.container{position:relative;z-index:1;max-width:960px;margin:0 auto;padding:28px 24px 64px;display:flex;flex-direction:column;gap:16px;}
.hdr{display:flex;align-items:center;justify-content:space-between;gap:16px;flex-wrap:wrap;}
.hdr h1{font-size:22px;font-weight:600;letter-spacing:-0.02em;}
.sub{font-size:12.5px;color:var(--muted);margin-top:2px;}
.toolbar{display:flex;align-items:center;gap:10px;flex-wrap:wrap;}
.filter-chips{display:inline-flex;align-items:center;gap:6px;flex-wrap:wrap;}
.filter-chip{padding:5px 11px;border-radius:999px;border:1px solid var(--border);background:var(--surface);color:var(--muted);font-size:12px;font-weight:500;cursor:pointer;transition:border-color calc(150ms * var(--anim-scale)) ease,background calc(150ms * var(--anim-scale)) ease,color calc(150ms * var(--anim-scale)) ease;}
.filter-chip:hover{color:var(--fg);border-color:var(--accent-border);background:var(--hover);}
.filter-chip.active{color:var(--fg);background:var(--accent-soft);border-color:var(--accent-border);font-weight:600;}
.status-banner[hidden]{display:none;}
.empty-msg[hidden]{display:none;}
.clear-panel{gap:10px;}
.chk{display:inline-flex;align-items:center;gap:6px;font-size:13px;cursor:pointer;}
.form-grid{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:10px;}
.form-grid[hidden]{display:none;}
.span-2{grid-column:span 2;}
.list{gap:10px;}
.hist-date-group{display:flex;flex-direction:column;gap:8px;}
.hist-date-group[hidden]{display:none;}
.hist-date-hdr{position:sticky;top:0;z-index:3;padding:6px 10px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--surface);backdrop-filter:var(--glass-blur);-webkit-backdrop-filter:var(--glass-blur);font-size:12px;font-weight:700;letter-spacing:0.04em;text-transform:uppercase;color:var(--muted);}
.entry{display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap;padding:12px;border-radius:var(--card-r);border:1px solid var(--border);background:var(--input-bg);transition:border-color calc(150ms * var(--anim-scale)) ease,background calc(150ms * var(--anim-scale)) ease,transform calc(170ms * var(--anim-scale)) cubic-bezier(.34,1.56,.64,1);}
.entry:hover{border-color:var(--accent-border);transform:translateY(-1px);}
.entry[hidden]{display:none;}
.entry-link{text-decoration:none;color:inherit;}
.entry-title{font-size:13.5px;font-weight:600;}
.pw-site-link{background:none;border:none;padding:0;margin:0;font:inherit;font-weight:600;color:var(--fg);cursor:pointer;text-align:left;text-decoration:none;transition:opacity calc(140ms * var(--anim-scale)) ease;}
.pw-site-link:hover,.pw-site-link:focus-visible{color:var(--fg);text-decoration:underline;text-decoration-color:var(--accent);text-underline-offset:3px;text-decoration-thickness:2px;}
.pw-site-link:focus-visible{outline:2px solid var(--accent);outline-offset:2px;border-radius:2px;}
.entry-sub{font-size:12px;color:var(--muted);margin-top:2px;word-break:break-all;}
.pw-reveal{font-size:12px;margin-top:4px;color:var(--fg);}
.edit-inline{width:100%;padding-top:10px;border-top:1px solid var(--border);}
@media(max-width:640px){.form-grid{grid-template-columns:1fr;}.span-2{grid-column:span 1;}}
"#;

const CRASH_CSS: &str = r#"
.crash-wrap{position:relative;z-index:1;min-height:100vh;display:grid;place-items:center;padding:24px;}
.crash-card{max-width:480px;width:100%;border:1px solid var(--border);border-radius:var(--card-r);background:var(--surface);backdrop-filter:var(--glass-blur);-webkit-backdrop-filter:var(--glass-blur);box-shadow:var(--spec-shadow);padding:32px;display:flex;flex-direction:column;align-items:center;text-align:center;gap:14px;}
.crash-ico{width:56px;height:56px;border-radius:var(--card-r);display:grid;place-items:center;color:var(--danger-fg);background:rgba(239,68,68,.12);border:1px solid var(--danger-border);}
.crash-card h1{font-size:18px;font-weight:600;}
.crash-url{width:100%;padding:8px 10px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--input-bg);font-size:11.5px;word-break:break-all;color:var(--muted);}
"#;

fn serde_enum_str<T: serde::Serialize>(val: &T) -> String {
    serde_json::to_string(val)
        .unwrap_or_default()
        .trim_matches('"')
        .to_string()
}

fn clean_short_text(raw: &str, max_chars: usize) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() || t.chars().any(|c| c == '\0' || c.is_control()) {
        return None;
    }
    Some(t.chars().take(max_chars).collect())
}

fn clean_multiline_text(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .filter(|&c| c != '\0' && (!c.is_control() || c == '\n' || c == '\t'))
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_string()
}

fn normalize_domain_input(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('.');
    if trimmed.is_empty()
        || trimmed.chars().any(|c| c == '\0' || c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let has_wildcard = trimmed.starts_with("*.");
    let candidate = if has_wildcard {
        &trimmed[2..]
    } else if trimmed.contains("://") {
        let parsed = url::Url::parse(trimmed).ok()?;
        let host = parsed.host_str()?;
        return url::Host::parse(host)
            .ok()
            .map(|h| h.to_string().trim_end_matches('.').to_ascii_lowercase());
    } else {
        let no_path = trimmed.split('/').next().unwrap_or(trimmed);
        no_path.split('?').next().unwrap_or(no_path)
    };
    let clean = candidate.trim_matches('.');
    if clean.is_empty() || clean.contains('*') || clean.contains("..") {
        return None;
    }
    let host = url::Host::parse(clean).ok()?;
    let norm = host.to_string().trim_end_matches('.').to_ascii_lowercase();
    if norm.is_empty() || norm.contains("..") {
        return None;
    }
    if has_wildcard {
        Some(format!("*.{norm}"))
    } else {
        Some(norm)
    }
}

fn validate_profile_id(profile_id: Option<String>) -> Option<Option<String>> {
    match profile_id {
        None => Some(None),
        Some(raw) => {
            let t = raw.trim();
            if t.is_empty() {
                Some(None)
            } else if t.chars().count() > 128
                || t.chars()
                    .any(|c| c == '\0' || c.is_control() || matches!(c, '/' | '\\'))
                || t.contains("..")
            {
                None
            } else {
                Some(Some(t.to_string()))
            }
        }
    }
}

fn validate_nav_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    for route in [
        HOME_PAGE_URL,
        SETTINGS_PAGE_URL,
        PASSWORDS_PAGE_URL,
        HISTORY_PAGE_URL,
        DOWNLOADS_PAGE_URL,
        "about:blank",
    ] {
        if trimmed.eq_ignore_ascii_case(route) {
            return Some(route.to_string());
        }
    }
    validate_http_url(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{all_themes, theme_by_id};

    #[test]
    fn all_five_internal_pages_render_across_all_eight_themes_with_csp() {
        let mut settings = Settings::default();
        settings.adblock_paused_domains.insert("example.com".to_string());
        settings.custom_adblock_rules.push("||ads.example^".to_string());
        let workspaces = vec![WorkspaceSummary {
            id: 1,
            name: "Genel".to_string(),
            badge: "GN".to_string(),
            tab_count: 3,
        }];
        let perms = vec![SitePermissionEntry {
            origin: "https://meet.example".to_string(),
            permission: "microphone".to_string(),
            allowed: true,
        }];
        let pw_entries = vec![PasswordPageEntry {
            id: 7,
            site_name: "GitHub".to_string(),
            host: "github.com".to_string(),
            url: "https://github.com/login".to_string(),
            username: "user@example.com".to_string(),
            note: "work".to_string(),
        }];
        let hist_entries = vec![HistoryPageEntry {
            id: 42,
            url: "https://doc.rust-lang.org/".to_string(),
            title: "Rust Docs".to_string(),
            domain: "doc.rust-lang.org".to_string(),
            visit_count: 4,
            last_visited_ms: local_today_start_epoch_ms() + 1000,
            last_visited_label: "14:20".to_string(),
        }];
        let dl_entries = vec![
            DownloadPageEntry {
                id: 1,
                url: "https://example.com/a.zip".to_string(),
                filename: "a.zip".to_string(),
                dest_path: "C:\\Downloads\\a.zip".to_string(),
                status: "in_progress".to_string(),
                progress_percent: Some(42),
                bytes_received: 4_200_000,
                total_bytes: Some(10_000_000),
                created_label: "14:25".to_string(),
            },
            DownloadPageEntry {
                id: 2,
                url: "https://example.com/b.zip".to_string(),
                filename: "b.zip".to_string(),
                dest_path: "C:\\Downloads\\b.zip".to_string(),
                status: "completed".to_string(),
                progress_percent: Some(100),
                bytes_received: 2_000_000,
                total_bytes: Some(2_000_000),
                created_label: "14:10".to_string(),
            },
        ];

        assert_eq!(all_themes().len(), 8);
        assert_eq!(themes_in_family(ThemeFamily::SwissEditorial).len(), 4);
        assert_eq!(themes_in_family(ThemeFamily::SunsetGlass).len(), 4);
        for theme in all_themes() {
            let s_data = SettingsPageData {
                theme,
                settings: &settings,
                workspaces: &workspaces,
                site_permissions: &perms,
                adblock_refresh_status: Some("Güncel"),
                adblock_refreshing: false,
                update: UpdateBannerState {
                    status_text: "Yeni sürüm var".to_string(),
                    available_version: Some("1.0.0".to_string()),
                    missing_sha256: false,
                    release_notes: Some("Hız ve cam arayüz iyileştirmeleri".to_string()),
                    download_percent: Some(55),
                    busy: false,
                    restart_ready: false,
                    integrity_note: None,
                },
                is_private: false,
                chrome_all_importing: false,
                chrome_profiles_loading: false,
                chrome_profiles: &[],
                is_default_browser: false,
                status_message: None,
            };
            let p_data = PasswordsPageData {
                theme,
                entries: &pw_entries,
                total_count: pw_entries.len(),
                search_query: "",
                is_private: false,
                chrome_all_importing: false,
                status_message: Some("Kasa hazır"),
                animation_speed: AnimationSpeed::Normal,
                game_mode: false,
            };
            let h_data = HistoryPageData {
                theme,
                entries: &hist_entries,
                is_private: false,
                status_message: None,
                animation_speed: AnimationSpeed::Normal,
                game_mode: false,
            };
            let d_data = DownloadsPageData {
                theme,
                entries: &dl_entries,
                is_private: false,
                status_message: None,
                animation_speed: AnimationSpeed::Normal,
                game_mode: false,
            };
            let settings_html = render_settings_html(&s_data);
            assert!(settings_html.contains("D1 · Swiss Editorial"));
            assert!(settings_html.contains("D5 · Sunset Glass"));
            for code in ["D1", "D1a", "D1b", "D1c", "D5", "D5a", "D5b", "D5c"] {
                assert!(
                    settings_html.contains(&format!(r#"<span class="theme-code">{code}</span>"#)),
                    "missing code pill {code}"
                );
            }
            if theme.is_swiss() {
                assert!(settings_html.contains("--backdrop-op:0;"));
                assert!(settings_html.contains("--glass-blur:none;"));
            } else {
                assert!(settings_html.contains("--backdrop-op:1;"));
                assert!(settings_html.contains("--glass-blur:blur(24px) saturate(160%);"));
            }
            let pages = [
                settings_html,
                render_passwords_html(&p_data),
                render_history_html(&h_data),
                render_downloads_html(&d_data),
                render_crash_html(theme, "https://example.com", "Crash"),
            ];
            let expected_scheme = if theme.is_dark {
                "color-scheme:dark;"
            } else {
                "color-scheme:light;"
            };
            let expected_danger = if theme.is_dark {
                "--danger-fg:#F87171;"
            } else {
                "--danger-fg:#B91C1C;"
            };
            for page in pages {
                assert!(page.contains(INTERNAL_PAGE_CSP));
                assert!(page.contains(expected_scheme));
                assert!(page.contains(expected_danger));
                assert!(page.contains("::-webkit-scrollbar"));
                assert!(!page.contains("https://cdn"));
            }
        }
    }

    #[test]
    fn internal_pages_escape_xss_and_never_embed_plaintext_passwords() {
        let theme = theme_by_id(ThemeId::SunsetGlass);
        let xss = "<script>alert('xss')</script>\"'&";
        let crash = render_crash_html(theme, xss, xss);
        assert!(!crash.contains("<script>alert("));
        assert!(crash.contains("&lt;script&gt;alert(&#39;xss&#39;)&lt;/script&gt;"));

        let pw_html = render_passwords_html(&PasswordsPageData {
            theme,
            entries: &[PasswordPageEntry {
                id: 1,
                site_name: xss.to_string(),
                host: "example.com".to_string(),
                url: "https://example.com/login".to_string(),
                username: xss.to_string(),
                note: xss.to_string(),
            }],
            total_count: 505,
            search_query: "ex",
            is_private: false,
            chrome_all_importing: false,
            status_message: Some(xss),
            animation_speed: AnimationSpeed::Normal,
            game_mode: false,
        });
        assert!(!pw_html.contains("<script>alert("));
        assert!(pw_html.contains("window.__anvilRevealPassword"));
        assert!(pw_html.contains("15000"));
        assert!(pw_html.contains("1 / 505"));
        assert!(pw_html.contains("••••••••"));
        assert!(pw_html.contains("Onayla: Tümünü Sil"));

        // Verify light theme toggle knob & WCAG danger contrast fixes.
        let light_settings = render_settings_html(&SettingsPageData {
            theme: theme_by_id(ThemeId::SwissInk),
            settings: &Settings::default(),
            workspaces: &[WorkspaceSummary {
                id: 1,
                name: "Genel".to_string(),
                badge: "GN".to_string(),
                tab_count: 1,
            }],
            site_permissions: &[],
            adblock_refresh_status: None,
            adblock_refreshing: false,
            update: UpdateBannerState::default(),
            is_private: true,
            chrome_all_importing: false,
            chrome_profiles_loading: false,
            chrome_profiles: &[],
            is_default_browser: false,
            status_message: None,
        });
        assert!(light_settings.contains("--danger-fg:#B91C1C;"));
        assert!(light_settings.contains("background:var(--muted);"));
        assert!(light_settings.contains(".toggle.on .knob{transform:translateX(18px);background:var(--accent-fg);}"));
        assert!(light_settings.contains("border:1px solid transparent;"));
        assert!(light_settings.contains("scrollIntoView"));
        assert!(light_settings.contains("data-startup=\"RestoreSession\""));
        assert!(light_settings.contains("data-newtab=\"AnvilHome\""));
        assert!(light_settings.contains("data-autosleep=\"10\""));
        assert!(light_settings.contains("data-wsgrace=\"45\""));
        for val in ["off", "fast", "normal", "smooth", "cinematic"] {
            assert!(
                light_settings.contains(&format!(r#"data-animspeed="{val}""#)),
                "missing data-animspeed={val}"
            );
        }
        assert!(light_settings.contains("--anim-scale:1.00;"));
        assert!(light_settings.contains("anvilPanelIn"));
        assert!(light_settings.contains("neverSleepInput"));
        assert!(light_settings.contains("Gizli pencerede kalıcı veri kaydı"));
        assert!(light_settings.contains("data-ws-del=\"1\" data-armed=\"0\" disabled"));

        // Verify downloads live progress updater & history open_new_tab / arming.
        let dl_html = render_downloads_html(&DownloadsPageData {
            theme,
            entries: &[DownloadPageEntry {
                id: 9,
                url: "https://example.com/file.zip".to_string(),
                filename: "file.zip".to_string(),
                dest_path: "C:\\Downloads\\file.zip".to_string(),
                status: "in_progress".to_string(),
                progress_percent: Some(12),
                bytes_received: 1200,
                total_bytes: Some(10000),
                created_label: "Az önce".to_string(),
            }],
            is_private: false,
            status_message: None,
            animation_speed: AnimationSpeed::Normal,
            game_mode: false,
        });
        assert!(dl_html.contains("window.__anvilUpdateDownloadProgress"));
        assert!(dl_html.contains("data-dl-id=\"9\""));
        assert!(dl_html.contains("Emin misiniz?"));
        assert!(dl_html.contains(r#"id="dlSearch""#));
        assert!(dl_html.contains(r#"data-dl-filter="all""#));
        assert!(dl_html.contains(r#"data-dl-filter="active""#));
        assert!(dl_html.contains(r#"data-dl-filter="completed""#));
        assert!(dl_html.contains(r#"data-dl-filter="interrupted""#));
        assert!(dl_html.contains("1.2 KB / 9.8 KB"));
        assert_eq!(format_download_bytes(0), "0 B");
        assert_eq!(format_download_bytes(512), "512 B");
        assert_eq!(format_download_bytes(1536), "1.5 KB");
        assert_eq!(format_download_bytes(2_621_440), "2.5 MB");
        assert_eq!(format_download_bytes(2_147_483_648), "2.00 GB");

        let hist_html = render_history_html(&HistoryPageData {
            theme,
            entries: &[],
            is_private: false,
            status_message: None,
            animation_speed: AnimationSpeed::Off,
            game_mode: false,
        });
        assert!(hist_html.contains("--anim-scale:0.00;"));
        assert!(hist_html.contains(r#"<body class="theme-sunset-glass anim-off">"#));
        assert!(hist_html.contains("open_new_tab"));
        assert!(hist_html.contains("auxclick"));
        assert!(hist_html.contains("Emin misiniz?"));

        // Verify Wave 3 new settings & passwords/history messages.
        assert_eq!(
            parse_internal_message(r#"{"type":"set_startup_behavior","behavior":"OpenHomepage"}"#),
            Some(InternalPageMessage::SetStartupBehavior {
                behavior: StartupBehavior::OpenHomepage
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_new_tab_behavior","behavior":"Blank"}"#),
            Some(InternalPageMessage::SetNewTabBehavior {
                behavior: NewTabBehavior::Blank
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_auto_sleep_minutes","minutes":30}"#),
            Some(InternalPageMessage::SetAutoSleepMinutes { minutes: 30 })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_auto_sleep_minutes","minutes":9999}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_workspace_grace_seconds","seconds":120}"#),
            Some(InternalPageMessage::SetWorkspaceGraceSeconds { seconds: 120 })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_workspace_grace_seconds","seconds":9999}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"add_never_sleep_domain","domain":"https://Labs.Google/fx"}"#),
            Some(InternalPageMessage::AddNeverSleepDomain {
                domain: "labs.google".to_string()
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"add_never_sleep_domain","domain":"*.Example.COM."}"#),
            Some(InternalPageMessage::AddNeverSleepDomain {
                domain: "*.example.com".to_string()
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"remove_never_sleep_domain","domain":"labs.google"}"#),
            Some(InternalPageMessage::RemoveNeverSleepDomain {
                domain: "labs.google".to_string()
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"search_passwords","query":"  github  "}"#),
            Some(InternalPageMessage::SearchPasswords {
                query: "github".to_string()
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"open_new_tab","url":"https://example.org/"}"#),
            Some(InternalPageMessage::OpenNewTab {
                url: "https://example.org/".to_string()
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"open_new_tab","url":"javascript:alert(1)"}"#),
            None
        );

        // Verify parse_internal_message validation rules (strictly accepts only the 8 new ThemeIds).
        assert_eq!(
            parse_internal_message(r#"{"type":"set_theme","theme_id":"sunset-glass"}"#),
            Some(InternalPageMessage::SetTheme {
                theme_id: ThemeId::SunsetGlass
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_theme","theme_id":"swiss-ink"}"#),
            Some(InternalPageMessage::SetTheme {
                theme_id: ThemeId::SwissInk
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_theme","theme_id":"liquid-glass"}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_theme","theme_id":"OledCarbon"}"#),
            None
        );
        assert_eq!(
            parse_internal_message(
                r#"{"type":"set_custom_search_url","url":"https://kagi.com/search?q={query}"}"#
            ),
            Some(InternalPageMessage::SetCustomSearchUrl {
                url: Some("https://kagi.com/search?q={query}".to_string())
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_custom_search_url","url":"https://no-placeholder.com"}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_default_zoom_percent","percent":125}"#),
            Some(InternalPageMessage::SetDefaultZoomPercent { percent: 125 })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_default_zoom_percent","percent":400}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_toggle","key":"game_flow_mode","value":true}"#),
            Some(InternalPageMessage::SetToggle {
                key: "game_flow_mode".to_string(),
                value: true
            })
        );
        for (raw, expected) in [
            ("off", AnimationSpeed::Off),
            ("fast", AnimationSpeed::Fast),
            ("normal", AnimationSpeed::Normal),
            ("smooth", AnimationSpeed::Smooth),
            ("cinematic", AnimationSpeed::Cinematic),
        ] {
            let msg = format!(r#"{{"type":"set_animation_speed","speed":"{raw}"}}"#);
            assert_eq!(
                parse_internal_message(&msg),
                Some(InternalPageMessage::SetAnimationSpeed { speed: expected })
            );
        }
        assert_eq!(
            parse_internal_message(r#"{"type":"set_animation_speed","speed":"turbo"}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_toggle","key":"unknown_flag","value":true}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"clear_browsing_data","history":true,"cookies":false,"cache":true}"#),
            Some(InternalPageMessage::ClearBrowsingData {
                history: true,
                cookies: false,
                cache: true,
                range_hours: None,
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"clear_browsing_data","history":false,"cookies":false,"cache":false}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"reveal_password","id":0}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"navigate","url":"javascript:alert(1)"}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"reload_tab"}"#),
            Some(InternalPageMessage::ReloadTab)
        );
        // Verify ImportChromeAll profile_id parsing & path traversal rejection.
        assert_eq!(
            parse_internal_message(r#"{"type":"import_chrome_all"}"#),
            Some(InternalPageMessage::ImportChromeAll { profile_id: None })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"import_chrome_all","profile_id":null}"#),
            Some(InternalPageMessage::ImportChromeAll { profile_id: None })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"import_chrome_all","profile_id":"  "}"#),
            Some(InternalPageMessage::ImportChromeAll { profile_id: None })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"import_chrome_all","profile_id":"Chrome|Profile 1"}"#),
            Some(InternalPageMessage::ImportChromeAll {
                profile_id: Some("Chrome|Profile 1".to_string())
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"import_chrome_all","profile_id":"__all__"}"#),
            Some(InternalPageMessage::ImportChromeAll {
                profile_id: Some("__all__".to_string())
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"import_chrome_all","profile_id":"../../etc/passwd"}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"import_chrome_all","profile_id":"Chrome\\Default"}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"import_chrome_all","profile_id":"Chrome/Default"}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"import_chrome_all","profile_id":"bad\nctrl"}"#),
            None
        );
        let too_long = format!(r#"{{"type":"import_chrome_all","profile_id":"{}"}}"#, "a".repeat(129));
        assert_eq!(parse_internal_message(&too_long), None);

        // Verify profile selector & direct CSV button rendering in settings HTML.
        let profile_opts = [
            ChromeProfileOption {
                id: "Chrome|Default".to_string(),
                label: "Chrome — Mert (Default) · Yer İmleri, Şifreler".to_string(),
            },
            ChromeProfileOption {
                id: "Chrome|Profile 1".to_string(),
                label: "Chrome — İş (Profile 1) · Ayarlar".to_string(),
            },
        ];
        let multi_settings = render_settings_html(&SettingsPageData {
            theme: theme_by_id(ThemeId::SunsetGlass),
            settings: &Settings::default(),
            workspaces: &[],
            site_permissions: &[],
            adblock_refresh_status: None,
            adblock_refreshing: false,
            update: UpdateBannerState::default(),
            is_private: false,
            chrome_all_importing: false,
            chrome_profiles_loading: false,
            chrome_profiles: &profile_opts,
            is_default_browser: true,
            status_message: None,
        });
        assert!(multi_settings.contains(r#"id="chromeProfileSelect""#));
        assert!(multi_settings.contains(r#"value="Chrome|Default" selected"#));
        assert!(multi_settings.contains(r#"value="__all__">Tüm Profiller (Hepsini Birleştir)"#));
        assert!(multi_settings.contains(r#"id="refreshChromeProfilesBtn""#));
        assert!(multi_settings.contains(r#"id="importPasswordsCsvSettingsBtn""#));
        assert!(multi_settings.contains("Şifre CSV'si İçe Aktar"));

        // Verify Wave 2 messages & portable restart button rendering.
        assert_eq!(
            parse_internal_message(r#"{"type":"import_chrome_bookmarks_auto","profile_id":"__all__"}"#),
            Some(InternalPageMessage::ImportChromeBookmarksAuto {
                profile_id: Some("__all__".to_string())
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"import_chrome_bookmarks_auto"}"#),
            Some(InternalPageMessage::ImportChromeBookmarksAuto { profile_id: None })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"refresh_chrome_profiles"}"#),
            Some(InternalPageMessage::RefreshChromeProfiles)
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"restart_browser"}"#),
            Some(InternalPageMessage::RestartBrowser)
        );
        let restart_settings = render_settings_html(&SettingsPageData {
            theme: theme_by_id(ThemeId::SunsetGlass),
            settings: &Settings::default(),
            workspaces: &[],
            site_permissions: &[],
            adblock_refresh_status: None,
            adblock_refreshing: false,
            update: UpdateBannerState {
                status_text: "Güncellendi — yeniden başlatın".to_string(),
                available_version: None,
                missing_sha256: false,
                release_notes: None,
                download_percent: None,
                busy: false,
                restart_ready: true,
                integrity_note: Some("SHA-256 doğrulandı".to_string()),
            },
            is_private: false,
            chrome_all_importing: false,
            chrome_profiles_loading: true,
            chrome_profiles: &[],
            is_default_browser: false,
            status_message: None,
        });
        assert!(restart_settings.contains(r#"id="restartBrowserBtn""#));
        assert!(restart_settings.contains("Yeniden Başlat"));
        assert!(restart_settings.contains("Profiller taranıyor..."));
        assert!(restart_settings.contains("SHA-256 doğrulandı"));
    }

    #[test]
    fn wave3a_internal_pages_dom_patches_theme_parity_permissions_default_browser_and_zoom() {
        let settings = Settings {
            game_flow_mode: true,
            default_zoom_percent: 175,
            ..Default::default()
        };
        let perms = vec![
            SitePermissionEntry {
                origin: "https://meet.example".to_string(),
                permission: "microphone".to_string(),
                allowed: true,
            },
            SitePermissionEntry {
                origin: "https://video.example".to_string(),
                permission: "media_autoplay".to_string(),
                allowed: false,
            },
        ];

        // D1c comic-paper theme parity + game-mode + zoom 50..200 + default browser states.
        let s_not_default = render_settings_html(&SettingsPageData {
            theme: theme_by_id(ThemeId::SwissNewsprint),
            settings: &settings,
            workspaces: &[],
            site_permissions: &perms,
            adblock_refresh_status: None,
            adblock_refreshing: false,
            update: UpdateBannerState::default(),
            is_private: false,
            chrome_all_importing: false,
            chrome_profiles_loading: false,
            chrome_profiles: &[],
            is_default_browser: false,
            status_message: None,
        });
        assert!(s_not_default.contains(r#"<body class="comic-paper anim-off game-mode">"#));
        assert!(s_not_default.contains("box-shadow:4px 4px 0 #1F1A17"));
        assert!(s_not_default.contains("select option,select optgroup{background-color:var(--bg-base);color:var(--fg);}"));
        assert!(s_not_default.contains("window.__anvilPatchSettings"));
        assert!(s_not_default.contains("IntersectionObserver"));
        assert!(s_not_default.contains("Varsayılan Tarayıcı Yap"));
        assert!(s_not_default.contains("AnvilBrowser varsayılan tarayıcınız değil"));
        assert!(s_not_default.contains("Mikrofon"));
        assert!(s_not_default.contains("Otomatik Oynatma"));
        assert!(s_not_default.contains("data-set-perm-allow=\"true\""));
        assert!(s_not_default.contains("data-set-perm-allow=\"false\""));
        assert!(s_not_default.contains(r#"min="50" max="200""#));
        for pct in [75, 90, 100, 110, 125, 150, 175, 200] {
            assert!(s_not_default.contains(&format!(r#"data-zoom-preset="{pct}""#)));
        }

        let s_default = render_settings_html(&SettingsPageData {
            theme: theme_by_id(ThemeId::SwissBlueprint),
            settings: &Settings::default(),
            workspaces: &[],
            site_permissions: &[],
            adblock_refresh_status: None,
            adblock_refreshing: false,
            update: UpdateBannerState::default(),
            is_private: false,
            chrome_all_importing: false,
            chrome_profiles_loading: false,
            chrome_profiles: &[],
            is_default_browser: true,
            status_message: None,
        });
        assert!(s_default.contains(r#"<body class="theme-swiss-blueprint">"#));
        assert!(s_default.contains("AnvilBrowser şu anda varsayılan tarayıcınız"));
        assert!(s_default.contains("Windows Ayarlarını Aç"));

        // Passwords DOM patching, feedback, eye toggle, generator.
        let pw_html = render_passwords_html(&PasswordsPageData {
            theme: theme_by_id(ThemeId::SunsetGlass),
            entries: &[],
            total_count: 0,
            search_query: "",
            is_private: false,
            chrome_all_importing: false,
            status_message: None,
            animation_speed: AnimationSpeed::Normal,
            game_mode: true,
        });
        assert!(pw_html.contains(r#"<body class="theme-sunset-glass anim-off game-mode">"#));
        assert!(pw_html.contains("window.__anvilPatchPasswords"));
        assert!(pw_html.contains("window.__anvilRemovePasswordRow"));
        assert!(pw_html.contains("anvil_scroll_passwords"));
        assert!(pw_html.contains("window.__anvilPasswordFeedback"));
        assert!(pw_html.contains("Kopyalandı (30 sn)"));
        assert!(pw_html.contains("crypto.getRandomValues"));
        assert!(pw_html.contains(r#"id="pwEyeBtn""#));
        assert!(pw_html.contains(r#"id="pwGenBtn""#));

        // History backend search, time range select, in-place row remove.
        let hist_html = render_history_html(&HistoryPageData {
            theme: theme_by_id(ThemeId::DuskSplitGlass),
            entries: &[HistoryPageEntry {
                id: 99,
                url: "https://example.org/".to_string(),
                title: "Example".to_string(),
                domain: "example.org".to_string(),
                visit_count: 2,
                last_visited_ms: local_today_start_epoch_ms() + 1000,
                last_visited_label: "Az önce".to_string(),
            }],
            is_private: false,
            status_message: None,
            animation_speed: AnimationSpeed::Normal,
            game_mode: false,
        });
        assert!(hist_html.contains(r#"<body class="theme-dusk-split">"#));
        assert!(hist_html.contains("window.__anvilPatchHistory"));
        assert!(hist_html.contains("window.__anvilRemoveHistoryRow"));
        assert!(hist_html.contains(r#"id="clrRange""#));
        assert!(hist_html.contains("Son 1 saat"));
        assert!(hist_html.contains("Son 4 hafta"));
        assert!(hist_html.contains(r#"data-hist-id="99""#));

        // Message parsing for Wave 3A variants.
        assert_eq!(
            parse_internal_message(r#"{"type":"set_default_zoom_percent","percent":50}"#),
            Some(InternalPageMessage::SetDefaultZoomPercent { percent: 50 })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_default_zoom_percent","percent":200}"#),
            Some(InternalPageMessage::SetDefaultZoomPercent { percent: 200 })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_default_zoom_percent","percent":45}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_default_zoom_percent","percent":205}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"open_default_apps_settings"}"#),
            Some(InternalPageMessage::OpenDefaultAppsSettings)
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_site_permission","origin":"https://a.test","permission":"camera","allowed":false}"#),
            Some(InternalPageMessage::SetSitePermission {
                origin: "https://a.test".to_string(),
                permission: "camera".to_string(),
                allowed: false,
            })
        );
        // Invalid origin or unknown permission key must be rejected for SetSitePermission.
        assert_eq!(
            parse_internal_message(r#"{"type":"set_site_permission","origin":"javascript:alert(1)","permission":"camera","allowed":true}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_site_permission","origin":"not-a-url","permission":"camera","allowed":true}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_site_permission","origin":"https://a.test","permission":"unknown_perm","allowed":true}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_site_permission","origin":"https://a.test/path?q=1","permission":"MEDIA_AUTOPLAY","allowed":true}"#),
            Some(InternalPageMessage::SetSitePermission {
                origin: "https://a.test".to_string(),
                permission: "media_autoplay".to_string(),
                allowed: true,
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"search_history","query":"  rust  "}"#),
            Some(InternalPageMessage::SearchHistory {
                query: "rust".to_string(),
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"clear_browsing_data","history":true,"cookies":false,"cache":false,"range_hours":24}"#),
            Some(InternalPageMessage::ClearBrowsingData {
                history: true,
                cookies: false,
                cache: false,
                range_hours: Some(24),
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"clear_browsing_data","history":true,"cookies":false,"cache":false,"range_hours":0}"#),
            None
        );
    }

    #[test]
    fn wave2b_bookmarks_bar_toggle_and_passwords_open_site() {
        // 1. show_bookmarks_bar toggle in anvil://settings.
        assert_eq!(
            parse_internal_message(r#"{"type":"set_toggle","key":"show_bookmarks_bar","value":true}"#),
            Some(InternalPageMessage::SetToggle {
                key: "show_bookmarks_bar".to_string(),
                value: true,
            })
        );
        let settings_html = render_settings_html(&SettingsPageData {
            theme: theme_by_id(ThemeId::SunsetGlass),
            settings: &Settings {
                show_bookmarks_bar: true,
                ..Settings::default()
            },
            workspaces: &[],
            site_permissions: &[],
            adblock_refresh_status: None,
            adblock_refreshing: false,
            update: UpdateBannerState::default(),
            is_private: false,
            chrome_all_importing: false,
            chrome_profiles_loading: false,
            chrome_profiles: &[],
            is_default_browser: false,
            status_message: None,
        });
        assert!(settings_html.contains(r#"data-toggle="show_bookmarks_bar""#));
        assert!(settings_html.contains("Yer İmleri Çubuğu"));
        assert!(settings_html.contains("Ctrl+Shift+B"));

        // 2. password_entry_nav_url normalization & strict http/https scheme validation.
        assert_eq!(
            password_entry_nav_url("https://github.com/login", "github.com"),
            Some("https://github.com/login".to_string())
        );
        assert_eq!(
            password_entry_nav_url("http://localhost:3000/auth", "localhost:3000"),
            Some("http://localhost:3000/auth".to_string())
        );
        assert_eq!(
            password_entry_nav_url("", "github.com"),
            Some("https://github.com/".to_string())
        );
        assert_eq!(
            password_entry_nav_url("", "localhost:8080"),
            Some("https://localhost:8080/".to_string())
        );
        assert_eq!(
            password_entry_nav_url("javascript:alert(1)", "example.com"),
            None
        );
        assert_eq!(
            password_entry_nav_url("data:text/html,<h1>x</h1>", "example.com"),
            None
        );
        assert_eq!(
            password_entry_nav_url("file:///C:/Windows/cmd.exe", "example.com"),
            None
        );
        assert_eq!(password_entry_nav_url("", "javascript:alert(1)"), None);
        assert_eq!(password_entry_nav_url("", "bad host/path"), None);
        assert_eq!(password_entry_nav_url("", ""), None);

        // 3. OpenPasswordSite message parsing & scheme rejection.
        assert_eq!(
            parse_internal_message(r#"{"type":"open_password_site","url":"https://github.com/login"}"#),
            Some(InternalPageMessage::OpenPasswordSite {
                url: "https://github.com/login".to_string(),
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"open_password_site","url":"javascript:alert(1)"}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"open_password_site","url":"file:///C:/Windows/cmd.exe"}"#),
            None
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"open_password_site","url":"data:text/html,hi"}"#),
            None
        );

        // 4. Siteye Git button + pw-site-link rendering (and omission for invalid schemes).
        let pw_entries = vec![
            PasswordPageEntry {
                id: 10,
                site_name: "GitHub".to_string(),
                host: "github.com".to_string(),
                url: "https://github.com/login".to_string(),
                username: "dev@example.com".to_string(),
                note: String::new(),
            },
            PasswordPageEntry {
                id: 11,
                site_name: "HostOnly".to_string(),
                host: "accounts.example.org".to_string(),
                url: String::new(),
                username: "user".to_string(),
                note: String::new(),
            },
            PasswordPageEntry {
                id: 12,
                site_name: "BadScheme".to_string(),
                host: "evil.example".to_string(),
                url: "javascript:alert(1)".to_string(),
                username: "bad".to_string(),
                note: String::new(),
            },
        ];
        let pw_html = render_passwords_html(&PasswordsPageData {
            theme: theme_by_id(ThemeId::SwissNewsprint),
            entries: &pw_entries,
            total_count: 3,
            search_query: "",
            is_private: false,
            chrome_all_importing: false,
            status_message: None,
            animation_speed: AnimationSpeed::Normal,
            game_mode: false,
        });
        assert!(pw_html.contains(r#"class="pw-site-link" data-pw-open="https://github.com/login""#));
        assert!(pw_html.contains(r#"data-pw-open="https://github.com/login" title="https://github.com/login">Siteye Git</button>"#));
        assert!(pw_html.contains(r#"data-pw-open="https://accounts.example.org/""#));
        assert!(!pw_html.contains(r#"data-pw-open="javascript:"#));
        assert!(pw_html.contains("open_password_site"));
        assert!(!pw_html.contains("innerHTML"));
    }

    #[test]
    fn private_mode_settings_disables_show_bookmarks_bar_toggle() {
        let html = render_settings_html(&SettingsPageData {
            theme: theme_by_id(ThemeId::SunsetGlass),
            settings: &Settings {
                show_bookmarks_bar: true,
                ..Settings::default()
            },
            workspaces: &[],
            site_permissions: &[],
            adblock_refresh_status: None,
            adblock_refreshing: false,
            update: UpdateBannerState::default(),
            is_private: true,
            chrome_all_importing: false,
            chrome_profiles_loading: false,
            chrome_profiles: &[],
            is_default_browser: false,
            status_message: None,
        });
        assert!(html.contains(
            r#"class="toggle" role="switch" aria-checked="false" data-toggle="show_bookmarks_bar" disabled"#
        ));
        assert!(html.contains("Gizli pencerede yer işaretleri çubuğu devre dışıdır"));
    }

    #[test]
    fn wave2_settings_shortcuts_new_toggles_missing_sha256_and_history_date_grouping() {
        let settings = Settings::default();
        let html = render_settings_html(&SettingsPageData {
            theme: theme_by_id(ThemeId::SwissInk),
            settings: &settings,
            workspaces: &[],
            site_permissions: &[],
            adblock_refresh_status: None,
            adblock_refreshing: false,
            update: UpdateBannerState {
                status_text: "Yeni sürüm hazır: v0.10.0".to_string(),
                available_version: Some("0.10.0".to_string()),
                missing_sha256: true,
                release_notes: None,
                download_percent: None,
                busy: false,
                restart_ready: false,
                integrity_note: Some("SHA-256 eksik".to_string()),
            },
            is_private: false,
            chrome_all_importing: false,
            chrome_profiles_loading: false,
            chrome_profiles: &[],
            is_default_browser: false,
            status_message: None,
        });
        assert!(html.contains(r#"id="kisayollar""#));
        assert!(html.contains(r#"id="shortcutFilter""#));
        assert!(html.contains("Ctrl+/"));
        assert!(html.contains("Ctrl+Shift+C"));
        assert!(html.contains("Ctrl+Shift+L"));
        assert!(html.contains(r#"data-toggle="ctrl_tab_mru""#));
        assert!(html.contains(r#"data-toggle="sidebar_hover_expand""#));
        assert!(html.contains(r#"data-toggle="omnibox_search_suggestions""#));
        assert!(html.contains(r#"id="openReleasePageBtn""#));
        assert!(!html.contains(r#"class="btn btn-primary" id="installUpdateBtn""#));

        // Verify new toggles and messages parse cleanly.
        for key in [
            "ctrl_tab_mru",
            "sidebar_hover_expand",
            "omnibox_search_suggestions",
        ] {
            let raw = format!(r#"{{"type":"set_toggle","key":"{key}","value":true}}"#);
            assert_eq!(
                parse_internal_message(&raw),
                Some(InternalPageMessage::SetToggle {
                    key: key.to_string(),
                    value: true,
                })
            );
        }
        assert_eq!(
            parse_internal_message(r#"{"type":"open_release_page"}"#),
            Some(InternalPageMessage::OpenReleasePage)
        );
        assert_eq!(
            parse_internal_message(
                r#"{"type":"delete_history_domain","domain":"example.com","query":"rust"}"#
            ),
            Some(InternalPageMessage::DeleteHistoryDomain {
                domain: "example.com".to_string(),
                query: "rust".to_string(),
            })
        );

        // History date grouping classification and rendered sections + domain actions.
        let today_start = 1_700_000_000_000i64;
        assert_eq!(classify_history_date_group(today_start + 5_000, today_start), "Bugün");
        assert_eq!(
            classify_history_date_group(today_start - 10_000, today_start),
            "Dün"
        );
        assert_eq!(
            classify_history_date_group(today_start - 3 * 86_400_000, today_start),
            "Son 7 Gün"
        );
        assert_eq!(
            classify_history_date_group(today_start - 15 * 86_400_000, today_start),
            "Daha Eski"
        );

        let now_today = local_today_start_epoch_ms();
        let hist_html = render_history_html(&HistoryPageData {
            theme: theme_by_id(ThemeId::SunsetGlass),
            entries: &[
                HistoryPageEntry {
                    id: 1,
                    url: "https://example.com/today".to_string(),
                    title: "Today Page".to_string(),
                    domain: "example.com".to_string(),
                    visit_count: 1,
                    last_visited_ms: now_today + 60_000,
                    last_visited_label: "Az önce".to_string(),
                },
                HistoryPageEntry {
                    id: 2,
                    url: "https://old.example/archive".to_string(),
                    title: "Old Page".to_string(),
                    domain: "old.example".to_string(),
                    visit_count: 3,
                    last_visited_ms: now_today - 20 * 86_400_000,
                    last_visited_label: "20 gün önce".to_string(),
                },
            ],
            is_private: false,
            status_message: None,
            animation_speed: AnimationSpeed::Normal,
            game_mode: false,
        });
        assert!(hist_html.contains(r#"data-date-group="Bugün""#));
        assert!(hist_html.contains(r#"data-date-group="Daha Eski""#));
        assert!(hist_html.contains(r#"data-filter-domain="example.com""#));
        assert!(hist_html.contains(r#"data-del-domain="example.com""#));
        assert!(hist_html.contains("delete_history_domain"));
        assert!(!hist_html.contains("innerHTML"));
    }

    #[test]
    fn v0103_settings_gpu_acceleration_rendering_and_message_parsing() {
        let s = Settings {
            gpu_acceleration: GpuAccelerationMode::Hardware,
            ..Default::default()
        };
        let html = render_settings_html(&SettingsPageData {
            theme: theme_by_id(ThemeId::SwissInk),
            settings: &s,
            workspaces: &[],
            site_permissions: &[],
            adblock_refresh_status: None,
            adblock_refreshing: false,
            update: UpdateBannerState::default(),
            is_private: false,
            chrome_all_importing: false,
            chrome_profiles_loading: false,
            chrome_profiles: &[],
            is_default_browser: false,
            status_message: None,
        });
        assert!(html.contains(r#"data-gpumode="auto""#));
        assert!(html.contains(r#"class="seg-btn active" data-gpumode="hardware""#));
        assert!(html.contains(r#"data-gpumode="software""#));
        assert!(html.contains("set_gpu_acceleration"));

        let priv_html = render_settings_html(&SettingsPageData {
            theme: theme_by_id(ThemeId::SwissInk),
            settings: &s,
            workspaces: &[],
            site_permissions: &[],
            adblock_refresh_status: None,
            adblock_refreshing: false,
            update: UpdateBannerState::default(),
            is_private: true,
            chrome_all_importing: false,
            chrome_profiles_loading: false,
            chrome_profiles: &[],
            is_default_browser: false,
            status_message: None,
        });
        assert!(priv_html.contains(r#"data-gpumode="auto" disabled"#));

        assert_eq!(
            parse_internal_message(r#"{"type":"set_gpu_acceleration","mode":"auto"}"#),
            Some(InternalPageMessage::SetGpuAcceleration {
                mode: GpuAccelerationMode::Auto,
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_gpu_acceleration","mode":"hardware"}"#),
            Some(InternalPageMessage::SetGpuAcceleration {
                mode: GpuAccelerationMode::Hardware,
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_gpu_acceleration","mode":"software"}"#),
            Some(InternalPageMessage::SetGpuAcceleration {
                mode: GpuAccelerationMode::Software,
            })
        );
        assert_eq!(
            parse_internal_message(r#"{"type":"set_gpu_acceleration","mode":"bogus"}"#),
            None
        );
    }
}
