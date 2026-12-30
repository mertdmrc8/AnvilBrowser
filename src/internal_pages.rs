use std::fmt::Write as _;

use serde::Deserialize;

use crate::config::{
    AnimationSpeed, NewTabBehavior, SearchEngine, Settings, StartupBehavior, TabBarPosition,
    DOWNLOADS_PAGE_URL, HISTORY_PAGE_URL, HOME_PAGE_URL, PASSWORDS_PAGE_URL, SETTINGS_PAGE_URL,
};
use crate::theme::{themes_in_family, Color, ThemeFamily, ThemeId, ThemeTokens};

const MAX_INTERNAL_MESSAGE_BYTES: usize = 256 * 1024;
const MAX_FIELD_CHARS: usize = 2048;
const MAX_ADBLOCK_RULES: usize = 2000;
const MAX_ADBLOCK_RULE_CHARS: usize = 512;

pub const INTERNAL_PAGE_CSP: &str =
    "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:; form-action 'none'; base-uri 'none';";

const ALLOWED_TOGGLE_KEYS: [&str; 11] = [
    "hover_preview_enabled",
    "show_home_button",
    "show_ram_pill",
    "show_workspaces",
    "game_flow_mode",
    "adblock_enabled",
    "password_autosave_enabled",
    "general_autofill_enabled",
    "clear_history_on_exit",
    "confirm_close_multiple_tabs",
    "auto_check_updates",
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryPageEntry {
    pub url: String,
    pub title: String,
    pub domain: String,
    pub visit_count: i64,
    pub last_visited_label: String,
}

pub struct HistoryPageData<'a> {
    pub theme: &'a ThemeTokens,
    pub entries: &'a [HistoryPageEntry],
    pub is_private: bool,
    pub status_message: Option<&'a str>,
    pub animation_speed: AnimationSpeed,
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
    ResetSitePermission {
        origin: String,
        permission: String,
    },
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
    ImportPasswordsCsv,
    ExportPasswordsCsv,
    ClearAllPasswords,
    DeleteHistoryItem {
        url: String,
    },
    ClearBrowsingData {
        history: bool,
        cookies: bool,
        cache: bool,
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
            if (80..=150).contains(&percent) {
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
        InternalPageMessage::DeleteHistoryItem { url } => {
            let url = validate_nav_url(&url)?;
            Some(InternalPageMessage::DeleteHistoryItem { url })
        }
        InternalPageMessage::ClearBrowsingData {
            history,
            cookies,
            cache,
        } => {
            if history || cookies || cache {
                Some(InternalPageMessage::ClearBrowsingData {
                    history,
                    cookies,
                    cache,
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
        s.animation_speed.duration_scale(),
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
            r#"    <div class="status-banner">{}</div>"#,
            escape_html(msg)
        );
    }

    // Section 1: Genel
    let _ = write!(
        html,
        r#"    <section class="panel" id="genel" data-search="genel baslangic yeni sekme anasayfa arama motoru custom search homepage startup">
      <h2>Genel</h2>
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
    </section>
"#
    );

    // Section 2: Görünüm & 8 D1/D5 Tema
    html.push_str(
        r#"    <section class="panel" id="gorunum" data-search="gorunum tema d1 d5 swiss editorial sunset glass newsprint blueprint espresso dusk zoom sekme cubugu sol ust kenar oyun flow animasyon hizi animspeed">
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
            let bg = color_css(t.bg);
            let surf = color_css(t.surface);
            let acc = color_css(t.accent);
            let fg = color_css(t.fg);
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
    let _ = write!(
        html,
        r#"        </div>
      </div>
      <div class="row">
        <div class="row-meta"><div class="row-title">Varsayılan Yakınlaştırma</div><div class="row-sub">Yeni açılan sekmeler için %80 - %150 arası</div></div>
        <div class="row-inline">
          <input id="zoomRange" type="range" min="80" max="150" step="5" value="{zoom}">
          <span class="mono-pill" id="zoomVal">{zoom}%</span>
        </div>
      </div>
"#,
        zoom = s.default_zoom_percent.clamp(80, 150),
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
        r#"    <section class="panel" id="performans" data-search="performans uyku ram bellek otomatik sekme calisma alani gecikme asla uyutma">
      <h2>Performans &amp; Uyku</h2>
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
        <div class="chips">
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
        <div class="row-meta"><div class="row-title">Filtre Listeleri</div><div class="row-sub">{refresh_status}</div></div>
        <button type="button" class="btn" id="refreshAdblockBtn"{refresh_disabled}>{refresh_label}</button>
      </div>
      <div class="stack">
        <label class="row-title" for="customAdblockRules">Özel Adblock Kuralları</label>
        <textarea id="customAdblockRules" class="textarea" rows="5" placeholder="||example.com^&#10;@@||trusted.example^">{custom_rules_text}</textarea>
        <div class="end"><button type="button" class="btn btn-primary" id="saveAdblockRulesBtn">Kuralları Kaydet</button></div>
      </div>
      <div class="stack">
        <div class="row-title">Duraklatılan Alan Adları</div>
        <div class="chips">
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
        <div class="list">
"#,
    );
    if data.site_permissions.is_empty() {
        html.push_str(r#"          <div class="muted">Kaydedilmiş özel site izni yok.</div>"#);
    } else {
        for perm in data.site_permissions {
            let esc_origin = escape_html(&perm.origin);
            let esc_perm = escape_html(&perm.permission);
            let state_label = if perm.allowed { "İzin Verildi" } else { "Engellendi" };
            let _ = write!(
                html,
                r#"          <div class="list-row">
            <span class="grow"><strong>{esc_origin}</strong> <span class="muted">- {esc_perm}</span></span>
            <span class="pill-badge">{state_label}</span>
            <button type="button" class="btn btn-sm" data-reset-origin="{esc_origin}" data-reset-perm="{esc_perm}">Sıfırla</button>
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
        <div class="row-meta"><div class="row-title">İndirme Klasörü</div><div class="row-sub mono">{esc_dl_dir}</div></div>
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
    let integrity_sub = data
        .update
        .integrity_note
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| format!(r#"<div class="row-sub">{}</div>"#, escape_html(s)))
        .unwrap_or_default();
    let action_btn = if data.update.restart_ready {
        r#"<button type="button" class="btn btn-primary" id="restartBrowserBtn">Yeniden Başlat</button>"#.to_string()
    } else if let Some(ver) = &data.update.available_version {
        format!(
            r#"<button type="button" class="btn btn-primary" id="installUpdateBtn"{}>v{} Yükle</button>"#,
            if data.update.busy { " disabled" } else { "" },
            escape_html(ver)
        )
    } else {
        String::new()
    };
    let _ = write!(
        html,
        r#"      <div class="row">
        <div class="row-meta"><div class="row-title">Sürüm Durumu</div><div class="row-sub">{esc_upd_status}</div>{integrity_sub}</div>
        <div class="row-inline">
          <button type="button" class="btn" id="checkUpdatesBtn"{chk_dis}>Kontrol Et</button>
          {action_btn}
        </div>
      </div>
"#,
        chk_dis = if data.update.busy { " disabled" } else { "" },
    );
    if let Some(pct) = data.update.download_percent {
        let p = pct.min(100);
        let _ = write!(
            html,
            r#"      <div class="row">
        <div class="grow">
          <div class="progress-track"><div class="progress-fill" style="width:{p}%"></div></div>
          <div class="row-sub">İndiriliyor: %{p}</div>
        </div>
        <button type="button" class="btn btn-sm btn-danger" id="cancelUpdateBtn">İptal</button>
      </div>
"#
        );
    }
    if let Some(notes) = data.update.release_notes.as_deref().filter(|n| !n.trim().is_empty()) {
        let _ = writeln!(
            html,
            r#"      <div class="notes-box">{}</div>"#,
            escape_html(notes)
        );
    }
    html.push_str(
        r##"    </section>
  </main>
</div>
<script>
(function(){
  const SCROLL_KEY="anvil_scroll_settings";
  const saveScroll=()=>{try{sessionStorage.setItem(SCROLL_KEY,String(window.scrollY||0));}catch(_){}};
  const restoreScroll=()=>{try{const y=Number(sessionStorage.getItem(SCROLL_KEY)||0);if(y>0)window.scrollTo(0,y);}catch(_){}};
  window.addEventListener("scroll",saveScroll,{passive:true});
  if(document.readyState==="loading")document.addEventListener("DOMContentLoaded",restoreScroll);else restoreScroll();
  const post=(m)=>{saveScroll();try{window.chrome.webview.postMessage(JSON.stringify(m));}catch(_){}};
  const normalizeHttpOrBare=(raw)=>{
    let u=(raw||"").trim();
    if(!u)return null;
    if(!/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(u)&&u.includes(".")&&!/\s/.test(u)){u="https://"+u;}
    try{const p=new URL(u);if((p.protocol==="http:"||p.protocol==="https:")&&p.hostname)return u;}catch(_){}
    return null;
  };
  const showErr=(el,msg)=>{if(!el)return;if(msg){el.textContent=msg;el.hidden=false;}else{el.hidden=true;}};
  const q=document.getElementById("settingsSearch");
  const clearFilter=()=>{
    if(q)q.value="";
    document.querySelectorAll(".panel").forEach((p)=>{p.hidden=false;});
  };
  if(q)q.addEventListener("input",()=>{
    const needle=q.value.trim().toLocaleLowerCase("tr-TR");
    document.querySelectorAll(".panel").forEach((p)=>{
      const hay=((p.getAttribute("data-search")||"")+" "+p.textContent).toLocaleLowerCase("tr-TR");
      p.hidden=Boolean(needle)&&!hay.includes(needle);
    });
  });
  document.querySelectorAll("#navLinks .nav-item").forEach((a)=>a.addEventListener("click",(e)=>{
    e.preventDefault();
    clearFilter();
    document.querySelectorAll("#navLinks .nav-item").forEach((x)=>x.classList.toggle("active",x===a));
    const secId=a.getAttribute("data-sec");
    const target=secId&&document.getElementById(secId);
    if(target)target.scrollIntoView({behavior:"smooth",block:"start"});
  }));
  document.querySelectorAll("[data-nav]").forEach((b)=>b.addEventListener("click",()=>post({type:"navigate",url:b.getAttribute("data-nav")})));
  document.querySelectorAll("[data-startup]").forEach((b)=>b.addEventListener("click",()=>post({type:"set_startup_behavior",behavior:b.getAttribute("data-startup")})));
  document.querySelectorAll("[data-newtab]").forEach((b)=>b.addEventListener("click",()=>post({type:"set_new_tab_behavior",behavior:b.getAttribute("data-newtab")})));
  document.querySelectorAll("[data-autosleep]").forEach((b)=>b.addEventListener("click",()=>post({type:"set_auto_sleep_minutes",minutes:Number(b.getAttribute("data-autosleep"))})));
  document.querySelectorAll("[data-wsgrace]").forEach((b)=>b.addEventListener("click",()=>post({type:"set_workspace_grace_seconds",seconds:Number(b.getAttribute("data-wsgrace"))})));
  const sh=document.getElementById("saveHomepageBtn"),hi=document.getElementById("homepageInput"),hErr=document.getElementById("homepageErr");
  const submitHomepage=()=>{
    if(!hi)return;
    const raw=hi.value.trim();
    const lc=raw.toLowerCase();
    const validInternal=["anvil://home","anvil://settings","anvil://passwords","anvil://history","anvil://downloads","about:blank"].includes(lc);
    const u=validInternal?lc:normalizeHttpOrBare(raw);
    if(!u){showErr(hErr,"Geçerli bir adres girin (örn: anvil://home veya https://example.com).");return;}
    showErr(hErr,"");
    post({type:"set_homepage",url:u});
  };
  if(sh&&hi){
    sh.addEventListener("click",submitHomepage);
    hi.addEventListener("keydown",(e)=>{if(e.key==="Enter"){e.preventDefault();submitHomepage();}});
  }
  const es=document.getElementById("engineSelect");
  if(es)es.addEventListener("change",()=>post({type:"set_search_engine",engine:es.value}));
  const sc=document.getElementById("saveCustomSearchBtn"),ci=document.getElementById("customSearchInput"),cErr=document.getElementById("customSearchErr");
  const submitCustomSearch=()=>{
    if(!ci)return;
    const u=ci.value.trim();
    if(!u){showErr(cErr,"");post({type:"set_custom_search_url",url:null});return;}
    if(!u.includes("{query}")){showErr(cErr,"URL içinde {query} yer tutucusu bulunmalıdır.");return;}
    const probe=normalizeHttpOrBare(u.replace("{query}","test"));
    if(!probe){showErr(cErr,"Geçerli bir http/https arama URL'si girin.");return;}
    showErr(cErr,"");
    post({type:"set_custom_search_url",url:u.includes("://")?u:("https://"+u)});
  };
  if(sc&&ci){
    sc.addEventListener("click",submitCustomSearch);
    ci.addEventListener("keydown",(e)=>{if(e.key==="Enter"){e.preventDefault();submitCustomSearch();}});
  }
  const nsi=document.getElementById("neverSleepInput"),nsb=document.getElementById("addNeverSleepBtn"),nsErr=document.getElementById("neverSleepErr");
  const submitNeverSleep=()=>{
    if(!nsi)return;
    const raw=nsi.value.trim();
    if(!raw||/\s/.test(raw)||(!raw.includes(".")&&raw.toLowerCase()!=="localhost")){
      showErr(nsErr,"Geçerli bir alan adı girin (örn: labs.google veya *.example.com).");
      return;
    }
    showErr(nsErr,"");
    post({type:"add_never_sleep_domain",domain:raw});
    nsi.value="";
  };
  if(nsb&&nsi){
    nsb.addEventListener("click",submitNeverSleep);
    nsi.addEventListener("keydown",(e)=>{if(e.key==="Enter"){e.preventDefault();submitNeverSleep();}});
  }
  document.querySelectorAll("[data-rm-never-sleep]").forEach((b)=>b.addEventListener("click",()=>post({type:"remove_never_sleep_domain",domain:b.getAttribute("data-rm-never-sleep")})));
  document.querySelectorAll("[data-theme]").forEach((b)=>b.addEventListener("click",()=>post({type:"set_theme",theme_id:b.getAttribute("data-theme")})));
  document.querySelectorAll("[data-tabpos]").forEach((b)=>b.addEventListener("click",()=>post({type:"set_tab_bar_position",position:b.getAttribute("data-tabpos")})));
  document.querySelectorAll("[data-sidebar]").forEach((b)=>b.addEventListener("click",()=>post({type:"set_sidebar_expanded",expanded:b.getAttribute("data-sidebar")==="true"})));
  document.querySelectorAll("[data-animspeed]").forEach((b)=>b.addEventListener("click",()=>post({type:"set_animation_speed",speed:b.getAttribute("data-animspeed")})));
  const zr=document.getElementById("zoomRange"),zv=document.getElementById("zoomVal");
  if(zr&&zv){
    zr.addEventListener("input",()=>{zv.textContent=zr.value+"%";});
    zr.addEventListener("change",()=>post({type:"set_default_zoom_percent",percent:Number(zr.value)}));
  }
  document.querySelectorAll("[data-toggle]").forEach((b)=>b.addEventListener("click",()=>{
    const on=b.getAttribute("aria-checked")==="true";
    post({type:"set_toggle",key:b.getAttribute("data-toggle"),value:!on});
  }));
  const aw=document.getElementById("addWsBtn"),wn=document.getElementById("newWsName");
  const submitAddWs=()=>{if(wn&&wn.value.trim()){post({type:"add_workspace",name:wn.value.trim()});wn.value="";}};
  if(aw&&wn){
    aw.addEventListener("click",submitAddWs);
    wn.addEventListener("keydown",(e)=>{if(e.key==="Enter"){e.preventDefault();submitAddWs();}});
  }
  document.querySelectorAll("[data-ws-rename]").forEach((b)=>{
    const row=b.closest("[data-ws-id]"),inp=row&&row.querySelector(".ws-name-inp");
    const submitRename=()=>{const id=Number(b.getAttribute("data-ws-rename"));if(inp&&inp.value.trim())post({type:"rename_workspace",id,name:inp.value.trim()});};
    b.addEventListener("click",submitRename);
    if(inp)inp.addEventListener("keydown",(e)=>{if(e.key==="Enter"){e.preventDefault();submitRename();}});
  });
  document.querySelectorAll("[data-ws-del]").forEach((b)=>b.addEventListener("click",()=>{
    if(b.disabled)return;
    if(b.getAttribute("data-armed")==="1"){
      b.setAttribute("data-armed","0");b.textContent="Sil";
      post({type:"delete_workspace",id:Number(b.getAttribute("data-ws-del"))});
    }else{
      b.setAttribute("data-armed","1");b.textContent="Emin misiniz?";
      setTimeout(()=>{if(b.getAttribute("data-armed")==="1"){b.setAttribute("data-armed","0");b.textContent="Sil";}},4000);
    }
  }));
  const rb=document.getElementById("refreshAdblockBtn");
  if(rb)rb.addEventListener("click",()=>post({type:"refresh_adblock_lists"}));
  const sr=document.getElementById("saveAdblockRulesBtn"),rt=document.getElementById("customAdblockRules");
  if(sr&&rt)sr.addEventListener("click",()=>post({type:"set_custom_adblock_rules",rules:rt.value.split(/\r?\n/)}));
  document.querySelectorAll("[data-unpause-domain]").forEach((b)=>b.addEventListener("click",()=>post({type:"remove_adblock_paused_domain",domain:b.getAttribute("data-unpause-domain")})));
  document.querySelectorAll("[data-reset-origin]").forEach((b)=>b.addEventListener("click",()=>post({type:"reset_site_permission",origin:b.getAttribute("data-reset-origin"),permission:b.getAttribute("data-reset-perm")})));
  const bind=(id,msg)=>{const el=document.getElementById(id);if(el)el.addEventListener("click",()=>post(msg));};
  const ica=document.getElementById("importChromeAllBtn"),cps=document.getElementById("chromeProfileSelect");
  const selectedProfileId=()=>(cps&&cps.value)?cps.value:null;
  if(ica)ica.addEventListener("click",()=>post({type:"import_chrome_all",profile_id:selectedProfileId()}));
  const icAuto=document.getElementById("importChromeAutoBtn");
  if(icAuto)icAuto.addEventListener("click",()=>post({type:"import_chrome_bookmarks_auto",profile_id:selectedProfileId()}));
  bind("refreshChromeProfilesBtn",{type:"refresh_chrome_profiles"});
  bind("importPasswordsCsvSettingsBtn",{type:"import_passwords_csv"});
  bind("importChromeHtmlBtn",{type:"import_chrome_bookmarks_html"});
  bind("exportBookmarksBtn",{type:"export_bookmarks_html"});
  bind("pickDownloadDirBtn",{type:"pick_download_dir"});
  bind("resetDownloadDirBtn",{type:"reset_download_dir"});
  bind("checkUpdatesBtn",{type:"check_for_updates"});
  bind("installUpdateBtn",{type:"install_update"});
  bind("restartBrowserBtn",{type:"restart_browser"});
  bind("cancelUpdateBtn",{type:"cancel_update_download"});
})();
</script>
</body>
</html>
"##,
    );
    html
}

pub fn render_passwords_html(data: &PasswordsPageData<'_>) -> String {
    let mut html = String::with_capacity(20 * 1024);
    write_page_head(
        &mut html,
        "AnvilBrowser — Şifre Kasası",
        data.theme,
        data.animation_speed.duration_scale(),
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
        String::new()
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
    <input id="pwPass" class="inp" type="password" placeholder="Şifre" required>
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
            let _ = write!(
                html,
                r#"    <div class="entry" data-id="{id}" data-search="{esc_site} {esc_host} {esc_user}" data-site="{esc_site}" data-url="{esc_url}" data-user="{esc_user}" data-note="{esc_note}">
      <div class="grow">
        <div class="entry-title">{esc_site} <span class="muted">({esc_host})</span></div>
        <div class="entry-sub">{esc_user}</div>
        <div class="pw-reveal mono" id="pw-val-{id}">••••••••</div>
      </div>
      <div class="row-inline">
        <button type="button" class="btn btn-sm" data-act="reveal" data-id="{id}" data-revealed="0">Göster</button>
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

    html.push_str(
        r##"  </div>
</div>
<script>
(function(){
  const SCROLL_KEY="anvil_scroll_passwords";
  const FOCUS_KEY="anvil_pw_search_focus";
  const saveScroll=()=>{try{sessionStorage.setItem(SCROLL_KEY,String(window.scrollY||0));}catch(_){}};
  const restoreScroll=()=>{
    try{
      const y=Number(sessionStorage.getItem(SCROLL_KEY)||0);
      if(y>0)window.scrollTo(0,y);
      if(sessionStorage.getItem(FOCUS_KEY)==="1"){
        sessionStorage.removeItem(FOCUS_KEY);
        const inp=document.getElementById("pwSearch");
        if(inp){inp.focus();const len=inp.value.length;inp.setSelectionRange(len,len);}
      }
    }catch(_){}
  };
  window.addEventListener("scroll",saveScroll,{passive:true});
  if(document.readyState==="loading")document.addEventListener("DOMContentLoaded",restoreScroll);else restoreScroll();
  const post=(m)=>{saveScroll();try{window.chrome.webview.postMessage(JSON.stringify(m));}catch(_){}};
  const normalizeHttp=(raw)=>{
    let u=(raw||"").trim();
    if(!u)return null;
    if(!/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(u)&&u.includes(".")&&!/\s/.test(u)){u="https://"+u;}
    try{const p=new URL(u);if((p.protocol==="http:"||p.protocol==="https:")&&p.hostname)return u;}catch(_){}
    return null;
  };
  const revealTimers=new Map();
  const maskPassword=(id)=>{
    const t=revealTimers.get(id);
    if(t){clearTimeout(t);revealTimers.delete(id);}
    const el=document.getElementById("pw-val-"+id);
    if(el)el.textContent="••••••••";
    const btn=document.querySelector('[data-act="reveal"][data-id="'+id+'"]');
    if(btn){btn.setAttribute("data-revealed","0");btn.textContent="Göster";}
  };
  window.__anvilShowStatus=(msg)=>{
    const el=document.getElementById("pwStatusBanner");
    if(!el)return;
    if(msg&&String(msg).trim()){el.textContent=String(msg);el.hidden=false;}else{el.textContent="";el.hidden=true;}
  };
  window.__anvilRevealPassword=(id,plain)=>{
    const el=document.getElementById("pw-val-"+id);
    if(el)el.textContent=plain||"";
    const btn=document.querySelector('[data-act="reveal"][data-id="'+id+'"]');
    if(btn){btn.setAttribute("data-revealed","1");btn.textContent="Gizle";}
    const prev=revealTimers.get(id);
    if(prev)clearTimeout(prev);
    revealTimers.set(id,setTimeout(()=>maskPassword(id),15000));
  };
  const af=document.getElementById("addPwForm"),tb=document.getElementById("toggleAddPwBtn"),cb=document.getElementById("cancelAddPwBtn"),ape=document.getElementById("addPwErr");
  if(tb&&af)tb.addEventListener("click",()=>{af.hidden=!af.hidden;if(ape)ape.hidden=true;});
  if(cb&&af)cb.addEventListener("click",()=>{af.hidden=true;if(ape)ape.hidden=true;});
  if(af)af.addEventListener("submit",(e)=>{
    e.preventDefault();
    const url=normalizeHttp(document.getElementById("pwUrl").value);
    const pw=document.getElementById("pwPass").value;
    if(!url){if(ape){ape.textContent="Geçerli bir web adresi girin (örn: github.com veya https://example.com).";ape.hidden=false;}return;}
    if(!pw){if(ape){ape.textContent="Şifre alanı boş bırakılamaz.";ape.hidden=false;}return;}
    if(ape)ape.hidden=true;
    post({
      type:"add_password",
      site_name:document.getElementById("pwSite").value.trim(),
      url,
      username:document.getElementById("pwUser").value.trim(),
      password:pw,
      note:document.getElementById("pwNote").value.trim(),
    });
    af.reset();af.hidden=true;
  });
  const sr=document.getElementById("pwSearch");
  let srTimer=null;
  const sendPwSearch=()=>{
    if(!sr)return;
    try{sessionStorage.setItem(FOCUS_KEY,"1");}catch(_){}
    post({type:"search_passwords",query:sr.value.trim()});
  };
  if(sr){
    sr.addEventListener("input",()=>{
      const n=sr.value.trim().toLocaleLowerCase("tr-TR");
      document.querySelectorAll("#pwList .entry").forEach((el)=>{
        el.hidden=Boolean(n)&&!(el.getAttribute("data-search")||"").toLocaleLowerCase("tr-TR").includes(n);
      });
      if(srTimer)clearTimeout(srTimer);
      srTimer=setTimeout(sendPwSearch,250);
    });
    sr.addEventListener("keydown",(e)=>{
      if(e.key==="Enter"){e.preventDefault();if(srTimer)clearTimeout(srTimer);sendPwSearch();}
    });
  }
  const icAll=document.getElementById("importChromeAllPwBtn"),ic=document.getElementById("importCsvBtn"),ec=document.getElementById("exportCsvBtn");
  if(icAll)icAll.addEventListener("click",()=>post({type:"import_chrome_all",profile_id:"__all__"}));
  if(ic)ic.addEventListener("click",()=>post({type:"import_passwords_csv"}));
  if(ec)ec.addEventListener("click",()=>post({type:"export_passwords_csv"}));
  const ca=document.getElementById("clearAllPwBtn");
  if(ca)ca.addEventListener("click",()=>{
    if(ca.disabled)return;
    if(ca.getAttribute("data-armed")==="1"){
      post({type:"clear_all_passwords"});
      ca.setAttribute("data-armed","0");ca.textContent="Tüm Şifreleri Sil";
    }else{
      ca.setAttribute("data-armed","1");ca.textContent="Onayla: Tümünü Sil";
      setTimeout(()=>{if(ca.getAttribute("data-armed")==="1"){ca.setAttribute("data-armed","0");ca.textContent="Tüm Şifreleri Sil";}},5000);
    }
  });
  const list=document.getElementById("pwList");
  if(list)list.addEventListener("click",(e)=>{
    const btn=e.target.closest("[data-act]");
    if(!btn||btn.disabled)return;
    const id=Number(btn.getAttribute("data-id"));
    const act=btn.getAttribute("data-act");
    const entry=btn.closest(".entry");
    if(act==="reveal"){
      if(btn.getAttribute("data-revealed")==="1"){maskPassword(id);}else{post({type:"reveal_password",id});}
      return;
    }
    if(act==="copy"){post({type:"copy_password",id});return;}
    if(act==="delete"){post({type:"delete_password",id});return;}
    if(act==="edit"&&entry){
      const ex=entry.querySelector(".edit-inline");if(ex){ex.remove();return;}
      const box=document.createElement("div");box.className="edit-inline form-grid";
      const mk=(ph,val,type)=>{const i=document.createElement("input");i.className="inp";i.type=type||"text";i.placeholder=ph;i.value=val||"";return i;};
      const si=mk("Site adı",entry.getAttribute("data-site"));
      const ui=mk("URL",entry.getAttribute("data-url"));
      const usi=mk("Kullanıcı",entry.getAttribute("data-user"));
      const pi=mk("Yeni şifre (değiştirmek için)","" ,"password");
      const ni=mk("Not",entry.getAttribute("data-note"));ni.classList.add("span-2");
      const errEl=document.createElement("div");errEl.className="form-err span-2";errEl.hidden=true;
      const acts=document.createElement("div");acts.className="row-inline end span-2";
      const cancel=document.createElement("button");cancel.type="button";cancel.className="btn btn-sm";cancel.textContent="Vazgeç";cancel.addEventListener("click",()=>box.remove());
      const save=document.createElement("button");save.type="button";save.className="btn btn-sm btn-primary";save.textContent="Kaydet";
      const submitEdit=()=>{
        const nu=normalizeHttp(ui.value);
        if(!nu){errEl.textContent="Geçerli bir web adresi girin (örn: github.com veya https://example.com).";errEl.hidden=false;return;}
        errEl.hidden=true;
        post({type:"update_password",id,site_name:si.value.trim(),url:nu,username:usi.value.trim(),password:pi.value||null,note:ni.value.trim()});
        box.remove();
      };
      const onKey=(ev)=>{if(ev.key==="Enter"){ev.preventDefault();submitEdit();}else if(ev.key==="Escape"){ev.preventDefault();box.remove();}};
      [si,ui,usi,pi,ni].forEach((el)=>el.addEventListener("keydown",onKey));
      save.addEventListener("click",submitEdit);
      acts.appendChild(cancel);acts.appendChild(save);
      box.appendChild(si);box.appendChild(ui);box.appendChild(usi);box.appendChild(pi);box.appendChild(ni);box.appendChild(errEl);box.appendChild(acts);
      entry.appendChild(box);
      si.focus();
    }
  });
})();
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
        data.animation_speed.duration_scale(),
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
        for e in data.entries {
            let esc_url = escape_html(&e.url);
            let esc_title = escape_html(if e.title.trim().is_empty() { &e.url } else { &e.title });
            let esc_domain = escape_html(&e.domain);
            let esc_time = escape_html(&e.last_visited_label);
            let _ = write!(
                html,
                r#"    <div class="entry" data-search="{esc_title} {esc_domain} {esc_url}">
      <a class="grow entry-link" href="{esc_url}" data-nav="{esc_url}">
        <div class="entry-title">{esc_title}</div>
        <div class="entry-sub">{esc_domain} · {esc_time} · {count} ziyaret</div>
      </a>
      <button type="button" class="btn btn-sm btn-danger" data-del-url="{esc_url}" title="Sil"{priv_dis}>x</button>
    </div>
"#,
                count = e.visit_count
            );
        }
    }

    html.push_str(
        r##"  </div>
</div>
<script>
(function(){
  const SCROLL_KEY="anvil_scroll_history";
  const saveScroll=()=>{try{sessionStorage.setItem(SCROLL_KEY,String(window.scrollY||0));}catch(_){}};
  const restoreScroll=()=>{try{const y=Number(sessionStorage.getItem(SCROLL_KEY)||0);if(y>0)window.scrollTo(0,y);}catch(_){}};
  window.addEventListener("scroll",saveScroll,{passive:true});
  if(document.readyState==="loading")document.addEventListener("DOMContentLoaded",restoreScroll);else restoreScroll();
  const post=(m)=>{saveScroll();try{window.chrome.webview.postMessage(JSON.stringify(m));}catch(_){}};
  const sr=document.getElementById("histSearch");
  if(sr)sr.addEventListener("input",()=>{
    const n=sr.value.trim().toLocaleLowerCase("tr-TR");
    document.querySelectorAll("#histList .entry").forEach((el)=>{
      el.hidden=Boolean(n)&&!(el.getAttribute("data-search")||"").toLocaleLowerCase("tr-TR").includes(n);
    });
  });
  const cd=document.getElementById("clearDataBtn");
  if(cd)cd.addEventListener("click",()=>{
    const history=document.getElementById("clrHistory").checked;
    const cookies=document.getElementById("clrCookies").checked;
    const cache=document.getElementById("clrCache").checked;
    if(!(history||cookies||cache))return;
    if(cd.getAttribute("data-armed")==="1"){
      cd.setAttribute("data-armed","0");cd.textContent="Seçili Verileri Temizle";
      post({type:"clear_browsing_data",history,cookies,cache});
    }else{
      cd.setAttribute("data-armed","1");cd.textContent="Emin misiniz?";
      setTimeout(()=>{if(cd.getAttribute("data-armed")==="1"){cd.setAttribute("data-armed","0");cd.textContent="Seçili Verileri Temizle";}},4000);
    }
  });
  const hl=document.getElementById("histList");
  if(hl){
    hl.addEventListener("click",(e)=>{
      const del=e.target.closest("[data-del-url]");
      if(del){if(!del.disabled)post({type:"delete_history_item",url:del.getAttribute("data-del-url")});return;}
      const a=e.target.closest("[data-nav]");
      if(a){e.preventDefault();post({type:(e.ctrlKey||e.metaKey)?"open_new_tab":"navigate",url:a.getAttribute("data-nav")});}
    });
    hl.addEventListener("auxclick",(e)=>{
      if(e.button!==1)return;
      const a=e.target.closest("[data-nav]");
      if(a){e.preventDefault();post({type:"open_new_tab",url:a.getAttribute("data-nav")});}
    });
  }
})();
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
        data.animation_speed.duration_scale(),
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
  const restoreScroll=()=>{try{const y=Number(sessionStorage.getItem(SCROLL_KEY)||0);if(y>0)window.scrollTo(0,y);}catch(_){}};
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
    render_crash_html_with_anim(theme, crashed_url, reason, AnimationSpeed::Normal)
}

pub fn render_crash_html_with_anim(
    theme: &ThemeTokens,
    crashed_url: &str,
    reason: &str,
    animation_speed: AnimationSpeed,
) -> String {
    let mut html = String::with_capacity(6 * 1024);
    write_page_head(
        &mut html,
        "AnvilBrowser — Sekme Hata Verdi",
        theme,
        animation_speed.duration_scale(),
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
    let checked = if on { "true" } else { "false" };
    let cls = if on { "toggle on" } else { "toggle" };
    let _ = write!(
        html,
        r#"      <div class="row">
        <div class="row-meta"><div class="row-title">{}</div><div class="row-sub">{}</div></div>
        <button type="button" class="{cls}" role="switch" aria-checked="{checked}" data-toggle="{key}"><span class="knob"></span></button>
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
    anim_scale: f32,
    extra_css: &str,
) {
    let scale = if anim_scale.is_finite() {
        anim_scale.max(0.0)
    } else {
        1.0
    };
    let body_cls = if scale <= 0.001 {
        r#" class="anim-off""#
    } else {
        ""
    };
    let base_backdrop = if theme.is_dark {
        Color::hex(0x000000)
    } else {
        Color::hex(0xFFFFFF)
    };
    let color_scheme = if theme.is_dark { "dark" } else { "light" };
    let bg_base = theme.bg.opaque_over(base_backdrop).to_hex_rgb();
    let surface = color_css(theme.surface);
    let fg = color_css(theme.fg);
    let muted = color_css(theme.muted_fg);
    let border = color_css(theme.border);
    let input_bg = color_css(theme.input_bg);
    let hover = color_css(theme.hover);
    let accent = color_css(theme.accent);
    let accent_fg = color_css(theme.accent_fg());
    let accent_soft = color_css(theme.accent_soft);
    let accent_border = color_css(theme.accent_border);
    let spec_top = color_css(theme.specular_top());
    let glow_a = color_css(theme.ambient_glow());
    let glow_b = color_css(theme.secondary_glow());
    let danger_fg = if theme.is_dark { "#F87171" } else { "#B91C1C" };
    let danger_border = if theme.is_dark {
        "rgba(248,113,113,.55)"
    } else {
        "rgba(185,28,28,.45)"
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
        14.0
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
:root{{color-scheme:{color_scheme};--anim-scale:{scale:.2};--bg-base:{bg_base};--surface:{surface};--fg:{fg};--muted:{muted};--border:{border};--input-bg:{input_bg};--hover:{hover};--accent:{accent};--accent-fg:{accent_fg};--accent-soft:{accent_soft};--accent-border:{accent_border};--danger-fg:{danger_fg};--danger-border:{danger_border};--spec-top:{spec_top};--glow-a:{glow_a};--glow-b:{glow_b};--backdrop-op:{backdrop_opacity};--glass-blur:{glass_blur};--spec-shadow:{spec_shadow};--card-r:{card_radius}px;--ctrl-r:{ctrl_r}px;}}
*{{box-sizing:border-box;margin:0;padding:0;}}
::-webkit-scrollbar{{width:8px;height:8px;}}
::-webkit-scrollbar-track{{background:transparent;}}
::-webkit-scrollbar-thumb{{background:var(--border);border-radius:999px;border:2px solid transparent;background-clip:content-box;}}
::-webkit-scrollbar-thumb:hover{{background:var(--accent-border);border:2px solid transparent;background-clip:content-box;}}
html{{min-height:100%;background:var(--bg-base);}}
body{{min-height:100vh;color:var(--fg);font-family:"Segoe UI Variable","Segoe UI",system-ui,-apple-system,sans-serif;-webkit-font-smoothing:antialiased;background:transparent;}}
body.anim-off *,body.anim-off *::before,body.anim-off *::after{{animation-duration:.01ms!important;animation-delay:0ms!important;animation-iteration-count:1!important;transition-duration:.01ms!important;scroll-behavior:auto!important;}}
@keyframes anvilPanelIn{{from{{opacity:0;transform:translateY(12px) scale(.985);}}to{{opacity:1;transform:translateY(0) scale(1);}}}}
.backdrop{{position:fixed;inset:0;pointer-events:none;z-index:0;opacity:var(--backdrop-op);background:radial-gradient(960px 460px at 50% -140px,var(--glow-a),transparent 72%),radial-gradient(760px 420px at 88% 12%,var(--glow-b),transparent 74%);}}
button,input,select,textarea{{font:inherit;color:inherit;}}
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
.inp,.sel,.textarea{{padding:7px 10px;border-radius:var(--ctrl-r);border:1px solid var(--border);background:var(--input-bg);font-size:12.5px;outline:none;transition:border-color calc(150ms * var(--anim-scale)) ease,box-shadow calc(160ms * var(--anim-scale)) ease;}}
.inp:focus,.sel:focus,.textarea:focus{{border-color:var(--accent);box-shadow:0 0 0 2px var(--accent-soft);}}
.sel{{max-width:380px;cursor:pointer;}}
.sel:disabled{{opacity:.55;cursor:not-allowed;}}
.inp-sm{{min-width:140px;}}
.textarea{{width:100%;resize:vertical;font-family:"JetBrains Mono","Consolas",monospace;font-size:12px;}}
.panel{{position:relative;z-index:1;border:1px solid var(--border);border-radius:var(--card-r);background:var(--surface);backdrop-filter:var(--glass-blur);-webkit-backdrop-filter:var(--glass-blur);box-shadow:var(--spec-shadow);padding:18px;display:flex;flex-direction:column;gap:14px;animation:anvilPanelIn calc(300ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1) backwards;}}
.pill-badge{{padding:2px 8px;border-radius:999px;background:var(--accent-soft);border:1px solid var(--accent-border);font-size:11px;font-weight:600;}}
.progress-track{{width:100%;height:6px;border-radius:999px;background:var(--input-bg);overflow:hidden;border:1px solid var(--border);margin-top:6px;}}
.progress-fill{{height:100%;background:var(--accent);transition:width calc(200ms * var(--anim-scale)) ease;}}
.status-banner{{padding:10px 14px;border-radius:var(--ctrl-r);border:1px solid var(--accent-border);background:var(--accent-soft);font-size:12.5px;animation:anvilPanelIn calc(240ms * var(--anim-scale)) cubic-bezier(.22,1,.36,1) backwards;}}
.empty-msg{{padding:28px;text-align:center;color:var(--muted);font-size:13px;}}
@media(prefers-reduced-motion:reduce){{*,*::before,*::after{{animation-duration:.01ms!important;animation-iteration-count:1!important;transition-duration:.01ms!important;scroll-behavior:auto!important;}}}}
{extra_css}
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
.entry{display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap;padding:12px;border-radius:var(--card-r);border:1px solid var(--border);background:var(--input-bg);transition:border-color calc(150ms * var(--anim-scale)) ease,background calc(150ms * var(--anim-scale)) ease,transform calc(170ms * var(--anim-scale)) cubic-bezier(.34,1.56,.64,1);}
.entry:hover{border-color:var(--accent-border);transform:translateY(-1px);}
.entry[hidden]{display:none;}
.entry-link{text-decoration:none;color:inherit;}
.entry-title{font-size:13.5px;font-weight:600;}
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

fn color_css(color: Color) -> String {
    if color.a == 0xFF {
        color.to_hex_rgb()
    } else {
        format!(
            "rgba({}, {}, {}, {:.3})",
            color.r,
            color.g,
            color.b,
            color.a as f32 / 255.0
        )
    }
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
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

fn validate_http_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_FIELD_CHARS
        || trimmed.chars().any(|c| c.is_control())
    {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    match parsed.scheme() {
        "http" | "https" if parsed.host_str().is_some() => Some(trimmed.to_string()),
        _ => None,
    }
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
            url: "https://doc.rust-lang.org/".to_string(),
            title: "Rust Docs".to_string(),
            domain: "doc.rust-lang.org".to_string(),
            visit_count: 4,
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
            };
            let h_data = HistoryPageData {
                theme,
                entries: &hist_entries,
                is_private: false,
                status_message: None,
                animation_speed: AnimationSpeed::Normal,
            };
            let d_data = DownloadsPageData {
                theme,
                entries: &dl_entries,
                is_private: false,
                status_message: None,
                animation_speed: AnimationSpeed::Normal,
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
        });
        assert!(hist_html.contains("--anim-scale:0.00;"));
        assert!(hist_html.contains(r#"<body class="anim-off">"#));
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
                cache: true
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
            status_message: None,
        });
        assert!(restart_settings.contains(r#"id="restartBrowserBtn""#));
        assert!(restart_settings.contains("Yeniden Başlat"));
        assert!(restart_settings.contains("Profiller taranıyor..."));
        assert!(restart_settings.contains("SHA-256 doğrulandı"));
    }
}
