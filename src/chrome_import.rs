use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use crate::config::{SearchEngine, Settings, StartupBehavior};
use crate::home_page::escape_html;
use crate::passwords::{self, ImportedCredential};
use crate::platform::webview::normalize_permission_origin;
use crate::storage::{
    fold_tr_unicode, normalize_site_zoom_host, Bookmark, DEFAULT_BOOKMARK_GROUP, MAX_SITE_ZOOM,
    MIN_SITE_ZOOM,
};

const MAX_IMPORTED_BOOKMARKS: usize = 20_000;
const MAX_IMPORTED_PASSWORDS: usize = 20_000;
const MAX_IMPORTED_SITE_ZOOMS: usize = 2_000;
const MAX_IMPORTED_PERMISSIONS: usize = 1_000;
const MAX_JSON_DEPTH: usize = 64;
const MAX_CHROME_JSON_BYTES: u64 = 20 * 1024 * 1024;
const MAX_LOGIN_DATA_BYTES: u64 = 64 * 1024 * 1024;
const MAX_FIREFOX_PLACES_BYTES: u64 = 512 * 1024 * 1024;
const MAX_URL_CHARS: usize = 2048;
const MAX_FOLDER_GROUP_CHARS: usize = 64;
const FILE_READ_RETRY_ATTEMPTS: usize = 3;
const FILE_READ_RETRY_BACKOFF_MS: u64 = 35;

pub const ALL_PROFILES_ID: &str = "__all__";
const BOOKMARK_MARKER_FILES: [&str; 4] = [
    "Bookmarks",
    "Bookmarks.bak",
    "Account Bookmarks",
    "Account Bookmarks.bak",
];
const PASSWORD_MARKER_FILES: [&str; 2] = ["Login Data", "Login Data For Account"];
const PROFILE_MARKER_FILES: [&str; 7] = [
    "Preferences",
    "Bookmarks",
    "Bookmarks.bak",
    "Account Bookmarks",
    "Account Bookmarks.bak",
    "Login Data",
    "Login Data For Account",
];
const IGNORED_USER_DATA_DIRS: [&str; 37] = [
    "Crashpad",
    "Crash Reports",
    "GrShaderCache",
    "ShaderCache",
    "GraphiteDawnCache",
    "Snapshots",
    "System Profile",
    "Guest Profile",
    "WidevineCdm",
    "Safe Browsing",
    "Subresource Filter",
    "ZxcvbnData",
    "OnDeviceHeadSuggestModel",
    "OptimizationHints",
    "MEIPreload",
    "Crowd Deny",
    "CertificateRevocation",
    "PKIMetadata",
    "hyphen-data",
    "extensions_crx_cache",
    "component_crx_cache",
    "screen_ai",
    "WasmTtsEngine",
    "Cache",
    "GPUCache",
    "Code Cache",
    "Extensions",
    "themes",
    "sidebars",
    "dictionaries",
    "Local Storage",
    "Session Storage",
    "IndexedDB",
    "Network",
    "Service Worker",
    "blob_storage",
    "databases",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedBookmark {
    pub url: String,
    pub title: String,
    pub group_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromeProfileDir {
    pub id: String,
    pub browser_name: &'static str,
    pub dir_name: String,
    pub user_data_dir: PathBuf,
    pub profile_dir: PathBuf,
    pub profile_name: String,
    pub has_bookmarks: bool,
    pub has_passwords: bool,
    pub has_preferences: bool,
}

impl ChromeProfileDir {
    /// Formats a user-facing label showing browser, friendly name, folder name,
    /// and detected bookmark/password presence.
    pub fn display_label(&self) -> String {
        let base = if self.profile_name != self.dir_name {
            format!("{} — {} ({})", self.browser_name, self.profile_name, self.dir_name)
        } else {
            format!("{} — {}", self.browser_name, self.dir_name)
        };
        let mut parts = Vec::new();
        if self.has_bookmarks {
            parts.push("Yer İmleri");
        }
        if self.has_passwords {
            parts.push("Şifreler");
        }
        if parts.is_empty() && self.has_preferences {
            parts.push("Ayarlar");
        }
        if parts.is_empty() {
            base
        } else {
            format!("{base} · {}", parts.join(", "))
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportedChromeSettings {
    pub startup_behavior: Option<StartupBehavior>,
    pub homepage_url: Option<String>,
    pub show_home_button: Option<bool>,
    pub search_engine: Option<SearchEngine>,
    pub custom_search_url: Option<String>,
    pub download_dir: Option<String>,
    pub password_autosave_enabled: Option<bool>,
    pub general_autofill_enabled: Option<bool>,
    pub default_zoom_percent: Option<u16>,
    pub site_zooms: Vec<(String, f64)>,
    pub site_permissions: Vec<(String, String, bool)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChromePasswordImportOutcome {
    pub credentials: Vec<ImportedCredential>,
    pub v20_protected_count: usize,
    pub failed_count: usize,
    pub warning: Option<String>,
}

fn zeroize_imported_credential(cred: &mut ImportedCredential) {
    // SAFETY: Overwrites bytes with valid ASCII 0x00, keeping UTF-8 validity intact.
    unsafe {
        passwords::zeroize_bytes(cred.password.as_bytes_mut());
    }
    cred.password.clear();
}

impl ChromePasswordImportOutcome {
    pub fn zeroize_secrets(&mut self) {
        for cred in &mut self.credentials {
            zeroize_imported_credential(cred);
        }
    }
}

impl Drop for ChromePasswordImportOutcome {
    fn drop(&mut self) {
        self.zeroize_secrets();
    }
}

#[derive(Debug)]
pub struct ChromeAllImportBundle {
    pub browser_name: &'static str,
    pub profile_name: String,
    pub settings: Option<ImportedChromeSettings>,
    pub bookmarks: Vec<ImportedBookmark>,
    pub passwords: ChromePasswordImportOutcome,
    pub warnings: Vec<String>,
}

impl ChromeAllImportBundle {
    pub fn zeroize_secrets(&mut self) {
        self.passwords.zeroize_secrets();
    }
}

impl Drop for ChromeAllImportBundle {
    fn drop(&mut self) {
        self.zeroize_secrets();
    }
}

struct ZeroizingVec(Vec<u8>);

impl ZeroizingVec {
    fn new(v: Vec<u8>) -> Self {
        Self(v)
    }

    fn as_slice(&self) -> &[u8] {
        &self.0
    }
}

impl Drop for ZeroizingVec {
    fn drop(&mut self) {
        passwords::zeroize_bytes(&mut self.0);
    }
}

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(sqlite_sidecar_path(&self.0, "-wal"));
        let _ = std::fs::remove_file(sqlite_sidecar_path(&self.0, "-shm"));
    }
}

fn sqlite_sidecar_path(db_path: &Path, suffix: &str) -> PathBuf {
    let mut os = db_path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

struct ZeroizingCredSet(std::collections::HashSet<(String, String, String)>);

impl ZeroizingCredSet {
    fn new() -> Self {
        Self(std::collections::HashSet::new())
    }

    fn insert(&mut self, host: String, username: String, password: String) -> bool {
        let entry = (host, username, password);
        if self.0.contains(&entry) {
            let (_, _, mut pw) = entry;
            // SAFETY: Overwrites bytes with valid ASCII 0x00, keeping UTF-8 validity intact.
            unsafe {
                passwords::zeroize_bytes(pw.as_bytes_mut());
            }
            return false;
        }
        self.0.insert(entry)
    }
}

impl Drop for ZeroizingCredSet {
    fn drop(&mut self) {
        for (_, _, mut pw) in self.0.drain() {
            // SAFETY: Overwrites bytes with valid ASCII 0x00, keeping UTF-8 validity intact.
            unsafe {
                passwords::zeroize_bytes(pw.as_bytes_mut());
            }
        }
    }
}

/// Canonicalizes an `http://` or `https://` bookmark URL via `url::Url::parse`
/// so `https://example.com` and `https://example.com/` always normalize identically.
pub fn canonicalize_bookmark_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return None;
    }
    Some(parsed.to_string())
}

/// Formats nested bookmark folders as `"Parent / Child"` (ignoring root boilerplate folders
/// and bounding total length to 64 characters).
pub(crate) fn format_folder_hierarchy(segments: &[String]) -> String {
    let clean: Vec<&str> = segments
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && !is_boilerplate_folder(s))
        .collect();
    if clean.is_empty() {
        return DEFAULT_BOOKMARK_GROUP.to_string();
    }
    let joined = clean.join(" / ");
    if joined.chars().count() <= MAX_FOLDER_GROUP_CHARS {
        return joined;
    }
    // Truncate cleanly to <= 64 chars without dangling separator.
    let truncated: String = joined.chars().take(MAX_FOLDER_GROUP_CHARS).collect();
    let trimmed = truncated.trim_end_matches(|c: char| c.is_whitespace() || c == '/');
    if trimmed.is_empty() {
        DEFAULT_BOOKMARK_GROUP.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Parses Chrome / Edge / Firefox Netscape HTML bookmark exports into flat
/// [`ImportedBookmark`] entries while preserving nested folder paths as `"Parent / Child"`.
/// Root/boilerplate folders map to `"Genel"`, only `http://` and `https://` URLs
/// are accepted, URLs are canonicalized & deduplicated, HTML entities are decoded,
/// and output is capped at 20,000 items.
pub fn parse_netscape_bookmarks_html(html: &str) -> Vec<ImportedBookmark> {
    let input = html.strip_prefix('\u{feff}').unwrap_or(html);
    let mut out = Vec::new();
    let mut seen_urls = std::collections::HashSet::new();
    let mut folder_stack: Vec<Option<String>> = Vec::new();
    let mut pending_folder: Option<String> = None;

    let bytes = input.as_bytes();
    let mut pos = 0usize;

    while pos < bytes.len() && out.len() < MAX_IMPORTED_BOOKMARKS {
        let Some(rel_lt) = input[pos..].find('<') else {
            break;
        };
        let tag_start = pos + rel_lt;
        if tag_start + 1 >= bytes.len() {
            break;
        }

        // Skip HTML comments cleanly so commented-out tags are ignored.
        if input[tag_start..].starts_with("<!--") {
            if let Some(end_rel) = input[tag_start + 4..].find("-->") {
                pos = tag_start + 4 + end_rel + 3;
                continue;
            }
            break;
        }

        let after_lt = &input[tag_start + 1..];
        let is_closing = after_lt.starts_with('/');
        let name_start = if is_closing {
            tag_start + 2
        } else {
            tag_start + 1
        };
        let name_end = input[name_start..]
            .find(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/'))
            .map(|r| name_start + r)
            .unwrap_or(bytes.len());
        let tag_name = &input[name_start..name_end];

        let Some(gt_rel) = find_tag_close(&input[name_end..]) else {
            break;
        };
        let tag_end = name_end + gt_rel;
        let attrs = &input[name_end..tag_end];
        let next_pos = tag_end + 1;

        if is_closing {
            if tag_name.eq_ignore_ascii_case("dl") {
                folder_stack.pop();
            }
            pos = next_pos;
            continue;
        }

        if tag_name.eq_ignore_ascii_case("dl") {
            let entry = pending_folder
                .take()
                .filter(|name| !is_boilerplate_folder(name));
            folder_stack.push(entry);
            pos = next_pos;
            continue;
        }

        if tag_name.eq_ignore_ascii_case("h3") {
            let (inner, after_close) = read_until_closing_tag(input, next_pos, "h3");
            let decoded = decode_html_entities(inner).trim().to_string();
            pending_folder = if decoded.is_empty() {
                None
            } else {
                Some(decoded)
            };
            pos = after_close;
            continue;
        }

        if tag_name.eq_ignore_ascii_case("a") {
            let (inner, after_close) = read_until_closing_tag(input, next_pos, "a");
            if let Some(raw_href) = extract_html_attr(attrs, "href") {
                let decoded_url = decode_html_entities(raw_href);
                if let Some(canonical_url) = canonicalize_bookmark_url(&decoded_url) {
                    if seen_urls.insert(canonical_url.clone()) {
                        let decoded_title = decode_html_entities(inner).trim().to_string();
                        let title = if decoded_title.is_empty() {
                            canonical_url.clone()
                        } else {
                            decoded_title
                        };
                        let segments: Vec<String> =
                            folder_stack.iter().flatten().cloned().collect();
                        let group_name = format_folder_hierarchy(&segments);
                        out.push(ImportedBookmark {
                            url: canonical_url,
                            title,
                            group_name,
                        });
                    }
                }
            }
            pos = after_close;
            continue;
        }

        pos = next_pos;
    }

    out
}

/// Parses Chrome / Edge native `Bookmarks` JSON (including Chrome 130+ Google Account
/// roots `account_bookmark_bar`, `account_other`, `account_synced`, and any other root
/// objects) recursively into deduplicated flat [`ImportedBookmark`] entries.
pub fn parse_chrome_bookmarks_json(json: &str) -> Result<Vec<ImportedBookmark>, String> {
    let stripped = json.strip_prefix('\u{feff}').unwrap_or(json);
    let root: Value = serde_json::from_str(stripped)
        .map_err(|err| format!("Bookmarks JSON ayrıştırılamadı: {err}"))?;
    let Some(roots) = root.get("roots").and_then(Value::as_object) else {
        return Err("Bookmarks JSON dosyasında 'roots' alanı bulunamadı.".to_string());
    };

    const KNOWN_ROOTS: [&str; 6] = [
        "bookmark_bar",
        "other",
        "synced",
        "account_bookmark_bar",
        "account_other",
        "account_synced",
    ];

    let mut out = Vec::new();
    let mut seen_urls = std::collections::HashSet::new();
    let mut folder_path = Vec::new();
    for key in KNOWN_ROOTS {
        if let Some(branch) = roots.get(key) {
            walk_chrome_bookmark_node(branch, &mut folder_path, 0, &mut out, &mut seen_urls);
        }
        if out.len() >= MAX_IMPORTED_BOOKMARKS {
            return Ok(out);
        }
    }
    let mut extra_keys: Vec<&String> = roots
        .keys()
        .filter(|k| !KNOWN_ROOTS.contains(&k.as_str()))
        .collect();
    extra_keys.sort();
    for key in extra_keys {
        if let Some(branch) = roots.get(key) {
            walk_chrome_bookmark_node(branch, &mut folder_path, 0, &mut out, &mut seen_urls);
        }
        if out.len() >= MAX_IMPORTED_BOOKMARKS {
            break;
        }
    }
    Ok(out)
}

fn walk_chrome_bookmark_node(
    node: &Value,
    folder_path: &mut Vec<String>,
    depth: usize,
    out: &mut Vec<ImportedBookmark>,
    seen_urls: &mut std::collections::HashSet<String>,
) {
    if depth > MAX_JSON_DEPTH || out.len() >= MAX_IMPORTED_BOOKMARKS {
        return;
    }
    let Some(obj) = node.as_object() else {
        return;
    };
    let node_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
    match node_type {
        "url" => {
            let Some(raw_url) = obj.get("url").and_then(Value::as_str) else {
                return;
            };
            let Some(canonical_url) = canonicalize_bookmark_url(raw_url) else {
                return;
            };
            if !seen_urls.insert(canonical_url.clone()) {
                return;
            }
            let raw_title = obj
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let title = if raw_title.is_empty() {
                canonical_url.clone()
            } else {
                raw_title.to_string()
            };
            let group_name = format_folder_hierarchy(folder_path);
            out.push(ImportedBookmark {
                url: canonical_url,
                title,
                group_name,
            });
        }
        "folder" => {
            let folder_name = obj
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let pushed = if depth > 0 && !folder_name.is_empty() && !is_boilerplate_folder(folder_name)
            {
                folder_path.push(folder_name.to_string());
                true
            } else {
                false
            };
            if let Some(children) = obj.get("children").and_then(Value::as_array) {
                for child in children {
                    walk_chrome_bookmark_node(child, folder_path, depth + 1, out, seen_urls);
                    if out.len() >= MAX_IMPORTED_BOOKMARKS {
                        break;
                    }
                }
            }
            if pushed {
                folder_path.pop();
            }
        }
        _ => {
            if let Some(children) = obj.get("children").and_then(Value::as_array) {
                for child in children {
                    walk_chrome_bookmark_node(child, folder_path, depth + 1, out, seen_urls);
                    if out.len() >= MAX_IMPORTED_BOOKMARKS {
                        break;
                    }
                }
            }
        }
    }
}

/// Auto-detects Chrome native `Bookmarks` JSON vs. Netscape bookmark HTML export
/// after stripping any leading UTF-8 BOM and whitespace.
pub fn parse_bookmarks_auto(content: &str) -> Result<Vec<ImportedBookmark>, String> {
    let trimmed = content.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if trimmed.starts_with('{') {
        parse_chrome_bookmarks_json(trimmed)
    } else if trimmed.starts_with('[') {
        Err("Desteklenmeyen JSON dizi biçimi: Chrome Bookmarks dosyası '{' ile başlamalıdır."
            .to_string())
    } else {
        Ok(parse_netscape_bookmarks_html(trimmed))
    }
}

/// Scans standard Chromium browser profile directories across `%LOCALAPPDATA%`
/// (Chrome, Chrome Beta, Chrome Canary, Edge, Brave, Vivaldi, Chromium, Yandex)
/// and `%APPDATA%` (Opera, Opera GX), accepting any non-system custom profile
/// directory name containing at least one non-empty marker file.
pub fn detect_all_chrome_profiles() -> Vec<ChromeProfileDir> {
    let local = std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let roaming = std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    detect_all_chrome_profiles_in_optional_roots(local.as_deref(), roaming.as_deref())
}

pub fn detect_all_chrome_profiles_in_base(local_app_data: &Path) -> Vec<ChromeProfileDir> {
    detect_all_chrome_profiles_in_optional_roots(Some(local_app_data), None)
}

pub fn detect_all_chrome_profiles_in_roots(
    local_app_data: &Path,
    roaming_app_data: Option<&Path>,
) -> Vec<ChromeProfileDir> {
    detect_all_chrome_profiles_in_optional_roots(Some(local_app_data), roaming_app_data)
}

pub fn detect_all_chrome_profiles_in_optional_roots(
    local_app_data: Option<&Path>,
    roaming_app_data: Option<&Path>,
) -> Vec<ChromeProfileDir> {
    let mut found: Vec<(u8, Option<SystemTime>, ChromeProfileDir)> = Vec::new();
    if let Some(local) = local_app_data {
        for (browser_name, user_data_dir) in [
            (
                "Chrome",
                local.join("Google").join("Chrome").join("User Data"),
            ),
            (
                "Chrome Beta",
                local
                    .join("Google")
                    .join("Chrome Beta")
                    .join("User Data"),
            ),
            (
                "Chrome Canary",
                local
                    .join("Google")
                    .join("Chrome SxS")
                    .join("User Data"),
            ),
            (
                "Edge",
                local.join("Microsoft").join("Edge").join("User Data"),
            ),
            (
                "Brave",
                local
                    .join("BraveSoftware")
                    .join("Brave-Browser")
                    .join("User Data"),
            ),
            ("Vivaldi", local.join("Vivaldi").join("User Data")),
            ("Chromium", local.join("Chromium").join("User Data")),
            (
                "Yandex",
                local
                    .join("Yandex")
                    .join("YandexBrowser")
                    .join("User Data"),
            ),
        ] {
            collect_profiles_in_user_data(browser_name, &user_data_dir, &mut found);
        }
    }
    if let Some(roaming) = roaming_app_data {
        collect_roaming_opera_profiles(roaming, &mut found);
        collect_firefox_profiles(roaming, &mut found);
    }
    sort_detected_profiles(found)
}

fn collect_firefox_profiles(
    roaming_app_data: &Path,
    out: &mut Vec<(u8, Option<SystemTime>, ChromeProfileDir)>,
) {
    let profiles_root = roaming_app_data
        .join("Mozilla")
        .join("Firefox")
        .join("Profiles");
    let Ok(entries) = std::fs::read_dir(&profiles_root) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_dir() || ft.is_symlink() {
            continue;
        }
        let profile_dir = entry.path();
        let places = profile_dir.join("places.sqlite");
        if !is_non_empty_file(&places) {
            continue;
        }
        let dir_name = entry.file_name().to_string_lossy().to_string();
        let profile_name = dir_name
            .split_once('.')
            .map(|(_, rest)| rest.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or(&dir_name)
            .to_string();
        let mtime = std::fs::metadata(&places)
            .ok()
            .and_then(|m| m.modified().ok());
        out.push((
            4, // bookmarks present
            mtime,
            ChromeProfileDir {
                id: format!("Firefox|{dir_name}"),
                browser_name: "Firefox",
                dir_name,
                user_data_dir: profiles_root.clone(),
                profile_dir,
                profile_name,
                has_bookmarks: true,
                has_passwords: false,
                has_preferences: false,
            },
        ));
    }
}

fn collect_roaming_opera_profiles(
    roaming_app_data: &Path,
    out: &mut Vec<(u8, Option<SystemTime>, ChromeProfileDir)>,
) {
    for (browser_name, opera_root) in [
        (
            "Opera",
            roaming_app_data.join("Opera Software").join("Opera Stable"),
        ),
        (
            "Opera GX",
            roaming_app_data
                .join("Opera Software")
                .join("Opera GX Stable"),
        ),
    ] {
        // Legacy Opera stores Bookmarks/Preferences directly in `Opera Stable\`;
        // modern Opera One / Opera GX also uses `Opera Stable\Default\` (and custom sub-profiles)
        // while keeping `Local State` in `Opera Stable\`.
        collect_single_root_profile(browser_name, &opera_root, out);
        collect_profiles_in_user_data(browser_name, &opera_root, out);
    }
}

fn sort_detected_profiles(
    mut found: Vec<(u8, Option<SystemTime>, ChromeProfileDir)>,
) -> Vec<ChromeProfileDir> {
    found.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| compare_system_time_desc(a.1, b.1))
            .then_with(|| a.2.browser_name.cmp(b.2.browser_name))
            .then_with(|| a.2.dir_name.cmp(&b.2.dir_name))
    });
    found.into_iter().map(|(_, _, profile)| profile).collect()
}

/// Returns the highest-scored detected Chromium browser profile across `%LOCALAPPDATA%`
/// and `%APPDATA%`.
pub fn detect_chrome_profile() -> Option<ChromeProfileDir> {
    detect_all_chrome_profiles().into_iter().next()
}

pub fn detect_chrome_profile_in_base(local_app_data: &Path) -> Option<ChromeProfileDir> {
    detect_all_chrome_profiles_in_base(local_app_data)
        .into_iter()
        .next()
}

fn collect_profiles_in_user_data(
    browser_name: &'static str,
    user_data_dir: &Path,
    out: &mut Vec<(u8, Option<SystemTime>, ChromeProfileDir)>,
) {
    let Ok(entries) = std::fs::read_dir(user_data_dir) else {
        return;
    };
    let name_cache = read_chrome_profile_name_cache(user_data_dir);
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_dir() || ft.is_symlink() {
            continue;
        }
        let file_name = entry.file_name();
        let dir_name = file_name.to_string_lossy().to_string();
        if is_ignored_user_data_subdir(&dir_name) {
            continue;
        }
        let profile_dir = entry.path();
        if let Some(record) = build_profile_record(
            browser_name,
            user_data_dir,
            &profile_dir,
            dir_name,
            &name_cache,
        ) {
            out.push(record);
        }
    }
}

fn collect_single_root_profile(
    browser_name: &'static str,
    profile_dir: &Path,
    out: &mut Vec<(u8, Option<SystemTime>, ChromeProfileDir)>,
) {
    let Ok(meta) = std::fs::symlink_metadata(profile_dir) else {
        return;
    };
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return;
    }
    let dir_name = profile_dir
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| browser_name.to_string());
    let name_cache = read_chrome_profile_name_cache(profile_dir);
    if let Some(record) = build_profile_record(
        browser_name,
        profile_dir,
        profile_dir,
        dir_name,
        &name_cache,
    ) {
        out.push(record);
    }
}

fn build_profile_record(
    browser_name: &'static str,
    user_data_dir: &Path,
    profile_dir: &Path,
    dir_name: String,
    name_cache: &BTreeMap<String, String>,
) -> Option<(u8, Option<SystemTime>, ChromeProfileDir)> {
    let mut has_any = false;
    let mut newest: Option<SystemTime> = None;
    for marker in PROFILE_MARKER_FILES {
        let p = profile_dir.join(marker);
        if is_non_empty_file(&p) {
            has_any = true;
            let mtime = std::fs::metadata(&p).ok().and_then(|m| m.modified().ok());
            if is_newer_time(mtime, newest) {
                newest = mtime;
            }
        }
    }
    if !has_any {
        return None;
    }
    let has_bookmarks = BOOKMARK_MARKER_FILES
        .iter()
        .any(|name| is_non_empty_file(&profile_dir.join(name)));
    let has_passwords = PASSWORD_MARKER_FILES
        .iter()
        .any(|name| is_non_empty_file(&profile_dir.join(name)));
    let has_preferences = is_non_empty_file(&profile_dir.join("Preferences"));

    let score = u8::from(has_bookmarks) * 4
        + u8::from(has_passwords) * 4
        + u8::from(has_preferences)
        + u8::from(browser_name == "Chrome") * 2;

    let profile_name = lookup_profile_display_name(name_cache, &dir_name)
        .unwrap_or_else(|| dir_name.clone());

    Some((
        score,
        newest,
        ChromeProfileDir {
            id: format!("{browser_name}|{dir_name}"),
            browser_name,
            dir_name,
            user_data_dir: user_data_dir.to_path_buf(),
            profile_dir: profile_dir.to_path_buf(),
            profile_name,
            has_bookmarks,
            has_passwords,
            has_preferences,
        },
    ))
}

fn is_non_empty_file(path: &Path) -> bool {
    std::fs::metadata(path)
        .ok()
        .is_some_and(|m| m.is_file() && m.len() > 0)
}

fn is_ignored_user_data_subdir(name: &str) -> bool {
    name.starts_with('.')
        || IGNORED_USER_DATA_DIRS
            .iter()
            .any(|ignored| name.eq_ignore_ascii_case(ignored))
}

fn is_newer_time(candidate: Option<SystemTime>, current: Option<SystemTime>) -> bool {
    match (candidate, current) {
        (Some(c), Some(p)) => c > p,
        (Some(_), None) => true,
        _ => false,
    }
}

fn compare_system_time_desc(a: Option<SystemTime>, b: Option<SystemTime>) -> std::cmp::Ordering {
    match (a, b) {
        (Some(ta), Some(tb)) => tb.cmp(&ta),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

fn read_chrome_profile_name_cache(user_data_dir: &Path) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Ok(raw) = read_file_bounded_utf8(&user_data_dir.join("Local State"), MAX_CHROME_JSON_BYTES)
    else {
        return map;
    };
    let stripped = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    let Ok(root) = serde_json::from_str::<Value>(stripped) else {
        return map;
    };
    let Some(cache) = root
        .get("profile")
        .and_then(|p| p.get("info_cache"))
        .and_then(Value::as_object)
    else {
        return map;
    };
    for (dir_key, info) in cache {
        let name = info
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                info.get("user_name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            });
        if let Some(n) = name {
            map.insert(dir_key.clone(), n.to_string());
        }
    }
    map
}

fn lookup_profile_display_name(cache: &BTreeMap<String, String>, dir_name: &str) -> Option<String> {
    cache.get(dir_name).cloned().or_else(|| {
        cache
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(dir_name))
            .map(|(_, v)| v.clone())
    })
}

/// Parses Chrome / Edge `Preferences` JSON into AnvilBrowser settings, site zoom
/// levels, and site permissions without mutating disk or failing on missing sections.
pub fn parse_chrome_preferences_json(json: &str) -> Result<ImportedChromeSettings, String> {
    if json.len() as u64 > MAX_CHROME_JSON_BYTES {
        return Err("Preferences dosyası çok büyük (en fazla 20 MB).".to_string());
    }
    let stripped = json.strip_prefix('\u{feff}').unwrap_or(json);
    let root: Value = serde_json::from_str(stripped)
        .map_err(|err| format!("Preferences JSON ayrıştırılamadı: {err}"))?;
    let Some(obj) = root.as_object() else {
        return Err("Preferences JSON kökü nesne olmalıdır.".to_string());
    };

    let mut out = ImportedChromeSettings::default();

    // Startup behavior
    if let Some(code) = obj
        .get("session")
        .and_then(|s| s.get("restore_on_startup"))
        .and_then(Value::as_i64)
    {
        out.startup_behavior = match code {
            1 => Some(StartupBehavior::RestoreSession),
            4 => Some(StartupBehavior::OpenHomepage),
            5 => Some(StartupBehavior::OpenNewTab),
            _ => None,
        };
    }

    // Homepage URL (ignored when homepage_is_newtabpage == true)
    let home_is_ntp = obj
        .get("homepage_is_newtabpage")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !home_is_ntp {
        if let Some(raw_home) = obj.get("homepage").and_then(Value::as_str).map(str::trim) {
            if is_http_or_https(raw_home) && raw_home.chars().count() <= MAX_URL_CHARS {
                out.homepage_url = Some(raw_home.to_string());
            }
        }
    }

    // Show home button
    out.show_home_button = obj
        .get("browser")
        .and_then(|b| b.get("show_home_button"))
        .and_then(Value::as_bool);

    // Search engine / custom search URL
    if let Some(tpl) = obj
        .get("default_search_provider_data")
        .and_then(|d| d.get("template_url_data"))
        .and_then(Value::as_object)
    {
        let short_name = tpl
            .get("short_name")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();
        let raw_url = tpl
            .get("url")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let lower_url = raw_url.to_ascii_lowercase();

        if short_name.contains("duckduckgo") || lower_url.contains("duckduckgo.com") {
            out.search_engine = Some(SearchEngine::DuckDuckGo);
        } else if short_name.contains("brave") || lower_url.contains("search.brave.com") {
            out.search_engine = Some(SearchEngine::Brave);
        } else if short_name.contains("bing") || lower_url.contains("bing.com") {
            out.search_engine = Some(SearchEngine::Bing);
        } else if short_name.contains("google") || lower_url.contains("google.") {
            out.search_engine = Some(SearchEngine::Google);
        } else if raw_url.contains("{searchTerms}") {
            let candidate = raw_url.replace("{searchTerms}", "{query}");
            let probe = candidate.replace("{query}", "test");
            if is_http_or_https(&probe)
                && candidate.chars().count() <= MAX_URL_CHARS
                && !candidate.chars().any(char::is_control)
            {
                out.custom_search_url = Some(candidate);
            }
        }
    }

    // Download directory (caller validates Path::is_dir())
    if let Some(dir) = obj
        .get("download")
        .and_then(|d| d.get("default_directory"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
    {
        out.download_dir = Some(dir.to_string());
    }

    // Password autosave & general autofill
    out.password_autosave_enabled = obj
        .get("credentials_enable_service")
        .and_then(Value::as_bool);
    out.general_autofill_enabled = obj
        .get("autofill")
        .and_then(|a| a.get("profile_enabled"))
        .and_then(Value::as_bool);

    // Default zoom level: Chrome stores log_{1.2}(zoom_factor)
    let default_zoom_level = obj
        .get("partition")
        .and_then(|p| p.get("default_zoom_level"))
        .and_then(extract_default_zoom_level)
        .or_else(|| {
            obj.get("profile")
                .and_then(|p| p.get("default_zoom_level"))
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
        });
    if let Some(level) = default_zoom_level {
        let factor = 1.2_f64.powf(level);
        if factor.is_finite() {
            let pct = (factor * 100.0).round().clamp(50.0, 200.0) as u16;
            out.default_zoom_percent = Some(pct);
        }
    }

    // Per-host zoom levels
    let mut zoom_map: BTreeMap<String, f64> = BTreeMap::new();
    if let Some(partitions) = obj
        .get("partition")
        .and_then(|p| p.get("per_host_zoom_levels"))
        .and_then(Value::as_object)
    {
        for (outer_key, outer_val) in partitions {
            if let Some(level) = outer_val.as_f64().filter(|v| v.is_finite()) {
                push_site_zoom(&mut zoom_map, outer_key, level);
                continue;
            }
            let Some(inner_obj) = outer_val.as_object() else {
                continue;
            };
            if let Some(direct_level) = inner_obj
                .get("zoom_level")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
            {
                push_site_zoom(&mut zoom_map, outer_key, direct_level);
                continue;
            }
            for (host_key, host_val) in inner_obj {
                let level = host_val
                    .as_f64()
                    .or_else(|| host_val.get("zoom_level").and_then(Value::as_f64));
                if let Some(lvl) = level.filter(|v| v.is_finite()) {
                    push_site_zoom(&mut zoom_map, host_key, lvl);
                }
                if zoom_map.len() >= MAX_IMPORTED_SITE_ZOOMS {
                    break;
                }
            }
            if zoom_map.len() >= MAX_IMPORTED_SITE_ZOOMS {
                break;
            }
        }
    }
    out.site_zooms = zoom_map.into_iter().collect();

    // Site content_settings.exceptions
    if let Some(exceptions) = obj
        .get("profile")
        .and_then(|p| p.get("content_settings"))
        .and_then(|c| c.get("exceptions"))
        .and_then(Value::as_object)
    {
        'outer: for (chrome_key, anvil_perm) in [
            ("media_stream_camera", "camera"),
            ("media_stream_mic", "microphone"),
            ("geolocation", "geolocation"),
            ("notifications", "notifications"),
            ("clipboard", "clipboard_read"),
        ] {
            let Some(entries) = exceptions.get(chrome_key).and_then(Value::as_object) else {
                continue;
            };
            for (pattern, entry) in entries {
                let raw_origin = pattern.split(',').next().unwrap_or("").trim();
                if raw_origin.is_empty() || raw_origin.contains('*') {
                    continue;
                }
                let Some(origin) = normalize_permission_origin(raw_origin) else {
                    continue;
                };
                let allowed = match entry.get("setting").and_then(Value::as_i64) {
                    Some(1) => true,
                    Some(2) => false,
                    _ => continue,
                };
                out.site_permissions
                    .push((origin, anvil_perm.to_string(), allowed));
                if out.site_permissions.len() >= MAX_IMPORTED_PERMISSIONS {
                    break 'outer;
                }
            }
        }
    }

    Ok(out)
}

fn extract_default_zoom_level(val: &Value) -> Option<f64> {
    if let Some(num) = val.as_f64().filter(|v| v.is_finite()) {
        return Some(num);
    }
    let map = val.as_object()?;
    map.get("x")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .or_else(|| map.values().find_map(|v| v.as_f64().filter(|n| n.is_finite())))
}

fn push_site_zoom(zoom_map: &mut BTreeMap<String, f64>, raw_host: &str, level: f64) {
    let Some(host) = normalize_site_zoom_host(raw_host) else {
        return;
    };
    if zoom_map.len() >= MAX_IMPORTED_SITE_ZOOMS && !zoom_map.contains_key(&host) {
        return;
    }
    let factor = 1.2_f64.powf(level);
    if !factor.is_finite() {
        return;
    }
    let clamped = factor.clamp(MIN_SITE_ZOOM, MAX_SITE_ZOOM);
    zoom_map.insert(host, clamped);
}

fn is_valid_custom_search_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 2048
        && !trimmed.chars().any(char::is_control)
        && trimmed.contains("{query}")
        && is_http_or_https(&trimmed.replace("{query}", "test"))
}

/// Applies imported Chrome settings onto [`Settings`] and returns the number of
/// settings fields / permission entries applied. Validates `download_dir` on disk.
pub fn apply_imported_chrome_settings(
    settings: &mut Settings,
    imported: &ImportedChromeSettings,
) -> usize {
    let mut count = 0usize;
    if let Some(beh) = imported.startup_behavior {
        settings.startup_behavior = beh;
        count += 1;
    }
    if let Some(ref url) = imported.homepage_url {
        if is_http_or_https(url) {
            settings.homepage_url = url.clone();
            count += 1;
        }
    }
    if let Some(show) = imported.show_home_button {
        settings.show_home_button = show;
        count += 1;
    }
    let safe_custom_search = imported
        .custom_search_url
        .as_deref()
        .filter(|u| is_valid_custom_search_url(u))
        .map(|u| u.trim().to_string());
    if let Some(eng) = imported.search_engine {
        settings.search_engine = eng;
        settings.custom_search_url = safe_custom_search;
        count += 1;
    } else if let Some(custom) = safe_custom_search {
        settings.custom_search_url = Some(custom);
        count += 1;
    }
    if let Some(ref dir) = imported.download_dir {
        if Path::new(dir).is_dir() {
            settings.download_dir = Some(dir.clone());
            count += 1;
        }
    }
    if let Some(val) = imported.password_autosave_enabled {
        settings.password_autosave_enabled = val;
        count += 1;
    }
    if let Some(val) = imported.general_autofill_enabled {
        settings.general_autofill_enabled = val;
        count += 1;
    }
    if let Some(pct) = imported.default_zoom_percent {
        settings.default_zoom_percent = pct.clamp(50, 200);
        count += 1;
    }
    for (origin, perm, allow) in &imported.site_permissions {
        if let Some(norm_origin) = normalize_permission_origin(origin) {
            settings
                .site_permissions
                .entry(norm_origin)
                .or_default()
                .insert(perm.clone(), *allow);
            count += 1;
        }
    }
    count
}

/// Decodes `os_crypt.encrypted_key` from Chrome / Edge `Local State` JSON and
/// strips the required 5-byte `"DPAPI"` prefix.
pub fn parse_chrome_local_state_dpapi_blob(local_state_json: &str) -> Result<Vec<u8>, String> {
    if local_state_json.len() as u64 > MAX_CHROME_JSON_BYTES {
        return Err("Local State dosyası çok büyük (en fazla 20 MB).".to_string());
    }
    let stripped = local_state_json
        .strip_prefix('\u{feff}')
        .unwrap_or(local_state_json);
    let root: Value = serde_json::from_str(stripped)
        .map_err(|err| format!("Local State JSON ayrıştırılamadı: {err}"))?;
    let b64 = root
        .get("os_crypt")
        .and_then(|o| o.get("encrypted_key"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Local State içinde 'os_crypt.encrypted_key' bulunamadı.".to_string())?;
    let decoded = ZeroizingVec::new(decode_base64(b64)?);
    let rest = decoded
        .as_slice()
        .strip_prefix(b"DPAPI")
        .ok_or_else(|| "Local State şifreleme anahtarı 'DPAPI' önekiyle başlamıyor.".to_string())?;
    Ok(rest.to_vec())
}

fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if !bytes.len().is_multiple_of(4) {
        return Err("Geçersiz Base64 uzunluğu.".to_string());
    }
    let chunks = bytes.as_chunks::<4>().0;
    let last_idx = chunks.len().saturating_sub(1);
    let mut out = Vec::with_capacity(chunks.len() * 3);
    for (idx, chunk) in chunks.iter().enumerate() {
        let a = val(chunk[0]).ok_or_else(|| "Geçersiz Base64 karakteri.".to_string())?;
        let b = val(chunk[1]).ok_or_else(|| "Geçersiz Base64 karakteri.".to_string())?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2]).ok_or_else(|| "Geçersiz Base64 karakteri.".to_string())?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3]).ok_or_else(|| "Geçersiz Base64 karakteri.".to_string())?;
                out.push((c << 6) | d);
            } else if idx != last_idx {
                return Err("Geçersiz Base64 dolgu konumu.".to_string());
            }
        } else if chunk[3] != b'=' {
            return Err("Geçersiz Base64 dolgu karakteri.".to_string());
        } else if idx != last_idx {
            return Err("Geçersiz Base64 dolgu konumu.".to_string());
        }
    }
    Ok(out)
}

#[cfg(windows)]
mod win_crypto {
    use std::ffi::c_void;
    use std::io::Write as _;
    use std::os::windows::ffi::OsStrExt as _;
    use std::path::Path;

    use super::ZeroizingVec;
    use crate::passwords::zeroize_bytes;

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;
    const BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION: u32 = 1;
    const GENERIC_READ: u32 = 0x8000_0000;
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    const FILE_SHARE_WRITE: u32 = 0x0000_0002;
    const FILE_SHARE_DELETE: u32 = 0x0000_0004;
    const OPEN_EXISTING: u32 = 3;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x0000_0080;
    const INVALID_HANDLE_VALUE: isize = -1;

    #[repr(C)]
    #[allow(clippy::upper_case_acronyms)]
    struct DATA_BLOB {
        cb_data: u32,
        pb_data: *mut u8,
    }

    #[repr(C)]
    #[allow(clippy::upper_case_acronyms)]
    struct BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
        cb_size: u32,
        dw_info_version: u32,
        pb_nonce: *mut u8,
        cb_nonce: u32,
        pb_auth_data: *mut u8,
        cb_auth_data: u32,
        pb_tag: *mut u8,
        cb_tag: u32,
        pb_mac_context: *mut u8,
        cb_mac_context: u32,
        cb_aad: u32,
        cb_data: u64,
        dw_flags: u32,
    }

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptUnprotectData(
            p_data_in: *const DATA_BLOB,
            ppsz_data_descr: *mut *mut u16,
            p_optional_entropy: *const DATA_BLOB,
            pv_reserved: *mut c_void,
            p_prompt_struct: *mut c_void,
            dw_flags: u32,
            p_data_out: *mut DATA_BLOB,
        ) -> i32;
    }

    #[link(name = "bcrypt")]
    extern "system" {
        fn BCryptOpenAlgorithmProvider(
            ph_algorithm: *mut *mut c_void,
            psz_alg_id: *const u16,
            psz_implementation: *const u16,
            dw_flags: u32,
        ) -> i32;
        fn BCryptCloseAlgorithmProvider(h_algorithm: *mut c_void, dw_flags: u32) -> i32;
        fn BCryptSetProperty(
            h_object: *mut c_void,
            psz_property: *const u16,
            pb_input: *const u8,
            cb_input: u32,
            dw_flags: u32,
        ) -> i32;
        fn BCryptGetProperty(
            h_object: *mut c_void,
            psz_property: *const u16,
            pb_output: *mut u8,
            cb_output: u32,
            pcb_result: *mut u32,
            dw_flags: u32,
        ) -> i32;
        fn BCryptGenerateSymmetricKey(
            h_algorithm: *mut c_void,
            ph_key: *mut *mut c_void,
            pb_key_object: *mut u8,
            cb_key_object: u32,
            pb_secret: *const u8,
            cb_secret: u32,
            dw_flags: u32,
        ) -> i32;
        fn BCryptDestroyKey(h_key: *mut c_void) -> i32;
        fn BCryptDecrypt(
            h_key: *mut c_void,
            pb_input: *const u8,
            cb_input: u32,
            p_padding_info: *mut c_void,
            pb_iv: *mut u8,
            cb_iv: u32,
            pb_output: *mut u8,
            cb_output: u32,
            pcb_result: *mut u32,
            dw_flags: u32,
        ) -> i32;
        #[cfg(test)]
        fn BCryptEncrypt(
            h_key: *mut c_void,
            pb_input: *const u8,
            cb_input: u32,
            p_padding_info: *mut c_void,
            pb_iv: *mut u8,
            cb_iv: u32,
            pb_output: *mut u8,
            cb_output: u32,
            pcb_result: *mut u32,
            dw_flags: u32,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(hmem: *mut c_void) -> *mut c_void;
        fn CreateFileW(
            lp_file_name: *const u16,
            dw_desired_access: u32,
            dw_share_mode: u32,
            lp_security_attributes: *mut c_void,
            dw_creation_disposition: u32,
            dw_flags_and_attributes: u32,
            h_template_file: isize,
        ) -> isize;
        fn GetFileSizeEx(h_file: isize, lp_file_size: *mut i64) -> i32;
        fn ReadFile(
            h_file: isize,
            lp_buffer: *mut u8,
            n_number_of_bytes_to_read: u32,
            lp_number_of_bytes_read: *mut u32,
            lp_overlapped: *mut c_void,
        ) -> i32;
        fn CloseHandle(h_object: isize) -> i32;
    }

    struct LocalBlobGuard(DATA_BLOB);

    impl Drop for LocalBlobGuard {
        fn drop(&mut self) {
            if !self.0.pb_data.is_null() {
                if self.0.cb_data > 0 {
                    let slice = unsafe {
                        std::slice::from_raw_parts_mut(self.0.pb_data, self.0.cb_data as usize)
                    };
                    zeroize_bytes(slice);
                }
                unsafe {
                    LocalFree(self.0.pb_data as *mut c_void);
                }
                self.0.pb_data = std::ptr::null_mut();
                self.0.cb_data = 0;
            }
        }
    }

    struct AlgGuard(*mut c_void);

    impl Drop for AlgGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    BCryptCloseAlgorithmProvider(self.0, 0);
                }
                self.0 = std::ptr::null_mut();
            }
        }
    }

    struct KeyGuard(*mut c_void);

    impl Drop for KeyGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    BCryptDestroyKey(self.0);
                }
                self.0 = std::ptr::null_mut();
            }
        }
    }

    struct HandleGuard(isize);

    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if self.0 != INVALID_HANDLE_VALUE && self.0 != 0 {
                unsafe {
                    CloseHandle(self.0);
                }
                self.0 = INVALID_HANDLE_VALUE;
            }
        }
    }

    fn utf16_z(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn dpapi_unprotect_no_entropy(ciphertext: &[u8]) -> Result<ZeroizingVec, String> {
        if ciphertext.is_empty() {
            return Err("DPAPI verisi boş.".to_string());
        }
        let cb_data = u32::try_from(ciphertext.len())
            .map_err(|_| "DPAPI verisi boyut sınırını aşıyor.".to_string())?;
        let in_blob = DATA_BLOB {
            cb_data,
            pb_data: ciphertext.as_ptr() as *mut u8,
        };
        let mut out_blob = DATA_BLOB {
            cb_data: 0,
            pb_data: std::ptr::null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &in_blob,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 {
            return Err("Standart DPAPI şifre çözme başarısız oldu.".to_string());
        }
        let guard = LocalBlobGuard(out_blob);
        let plain = if guard.0.pb_data.is_null() || guard.0.cb_data == 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(guard.0.pb_data, guard.0.cb_data as usize) }
                .to_vec()
        };
        Ok(ZeroizingVec::new(plain))
    }

    /// Holds CNG handles in strict Microsoft-documented drop order:
    /// 1) `key` (`BCryptDestroyKey`) while `pbKeyObject` and `alg` are still live,
    /// 2) `_key_obj` (zeroize & free `pbKeyObject`),
    /// 3) `_alg` (`BCryptCloseAlgorithmProvider`).
    struct AesGcmKey {
        key: KeyGuard,
        _key_obj: ZeroizingVec,
        _alg: AlgGuard,
    }

    fn open_aes_gcm_key(key: &[u8]) -> Result<AesGcmKey, String> {
        if key.len() != 32 {
            return Err("AES-256-GCM anahtarı 32 bayt olmalıdır.".to_string());
        }
        let alg_id = utf16_z("AES");
        let mut h_alg: *mut c_void = std::ptr::null_mut();
        let st = unsafe {
            BCryptOpenAlgorithmProvider(&mut h_alg, alg_id.as_ptr(), std::ptr::null(), 0)
        };
        if st < 0 || h_alg.is_null() {
            return Err(format!("BCryptOpenAlgorithmProvider başarısız: 0x{:08X}", st as u32));
        }
        let alg_guard = AlgGuard(h_alg);

        let chain_prop = utf16_z("ChainingMode");
        let chain_val = utf16_z("ChainingModeGCM");
        let chain_bytes = (chain_val.len() * 2) as u32;
        let st = unsafe {
            BCryptSetProperty(
                alg_guard.0,
                chain_prop.as_ptr(),
                chain_val.as_ptr() as *const u8,
                chain_bytes,
                0,
            )
        };
        if st < 0 {
            return Err(format!("BCryptSetProperty(GCM) başarısız: 0x{:08X}", st as u32));
        }

        let obj_len_prop = utf16_z("ObjectLength");
        let mut obj_len_bytes = [0u8; 4];
        let mut cb_result = 0u32;
        let st = unsafe {
            BCryptGetProperty(
                alg_guard.0,
                obj_len_prop.as_ptr(),
                obj_len_bytes.as_mut_ptr(),
                obj_len_bytes.len() as u32,
                &mut cb_result,
                0,
            )
        };
        if st < 0 || cb_result != 4 {
            return Err(format!("BCryptGetProperty(ObjectLength) başarısız: 0x{:08X}", st as u32));
        }
        let obj_len = u32::from_le_bytes(obj_len_bytes) as usize;
        if obj_len == 0 || obj_len > 1024 * 1024 {
            return Err("Geçersiz CNG anahtar nesnesi boyutu.".to_string());
        }
        let mut key_obj = ZeroizingVec::new(vec![0u8; obj_len]);
        let mut h_key: *mut c_void = std::ptr::null_mut();
        let st = unsafe {
            BCryptGenerateSymmetricKey(
                alg_guard.0,
                &mut h_key,
                key_obj.0.as_mut_ptr(),
                key_obj.0.len() as u32,
                key.as_ptr(),
                key.len() as u32,
                0,
            )
        };
        if st < 0 || h_key.is_null() {
            return Err(format!("BCryptGenerateSymmetricKey başarısız: 0x{:08X}", st as u32));
        }
        Ok(AesGcmKey {
            key: KeyGuard(h_key),
            _key_obj: key_obj,
            _alg: alg_guard,
        })
    }

    pub fn aes_256_gcm_decrypt_cng(
        key: &[u8],
        nonce: &[u8],
        ciphertext: &[u8],
        tag: &[u8],
    ) -> Result<ZeroizingVec, String> {
        if nonce.len() != 12 || tag.len() != 16 {
            return Err("Geçersiz AES-256-GCM nonce veya etiket boyutu.".to_string());
        }
        let ct_len = u32::try_from(ciphertext.len())
            .map_err(|_| "Şifreli veri boyut sınırını aşıyor.".to_string())?;
        let gcm_key = open_aes_gcm_key(key)?;
        let mut nonce_copy = ZeroizingVec::new(nonce.to_vec());
        let mut tag_copy = ZeroizingVec::new(tag.to_vec());
        let mut auth_info = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
            cb_size: std::mem::size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
            dw_info_version: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
            pb_nonce: nonce_copy.0.as_mut_ptr(),
            cb_nonce: nonce_copy.0.len() as u32,
            pb_auth_data: std::ptr::null_mut(),
            cb_auth_data: 0,
            pb_tag: tag_copy.0.as_mut_ptr(),
            cb_tag: tag_copy.0.len() as u32,
            pb_mac_context: std::ptr::null_mut(),
            cb_mac_context: 0,
            cb_aad: 0,
            cb_data: 0,
            dw_flags: 0,
        };
        let mut out = ZeroizingVec::new(vec![0u8; ciphertext.len().max(1)]);
        let mut bytes_written = 0u32;
        let input_ptr = if ciphertext.is_empty() {
            std::ptr::null()
        } else {
            ciphertext.as_ptr()
        };
        let out_cap = if ciphertext.is_empty() { 0 } else { ct_len };
        let st = unsafe {
            BCryptDecrypt(
                gcm_key.key.0,
                input_ptr,
                ct_len,
                &mut auth_info as *mut _ as *mut c_void,
                std::ptr::null_mut(),
                0,
                out.0.as_mut_ptr(),
                out_cap,
                &mut bytes_written,
                0,
            )
        };
        if st < 0 {
            return Err(format!("AES-256-GCM şifre çözme başarısız: 0x{:08X}", st as u32));
        }
        out.0.truncate(bytes_written as usize);
        Ok(out)
    }

    #[cfg(test)]
    pub fn aes_256_gcm_encrypt_cng(
        key: &[u8],
        nonce: &[u8],
        plaintext: &[u8],
    ) -> Result<(Vec<u8>, Vec<u8>), String> {
        let pt_len = u32::try_from(plaintext.len())
            .map_err(|_| "Veri boyut sınırını aşıyor.".to_string())?;
        let gcm_key = open_aes_gcm_key(key)?;
        let mut nonce_copy = nonce.to_vec();
        let mut tag = vec![0u8; 16];
        let mut auth_info = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
            cb_size: std::mem::size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
            dw_info_version: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
            pb_nonce: nonce_copy.as_mut_ptr(),
            cb_nonce: nonce_copy.len() as u32,
            pb_auth_data: std::ptr::null_mut(),
            cb_auth_data: 0,
            pb_tag: tag.as_mut_ptr(),
            cb_tag: tag.len() as u32,
            pb_mac_context: std::ptr::null_mut(),
            cb_mac_context: 0,
            cb_aad: 0,
            cb_data: 0,
            dw_flags: 0,
        };
        let mut ct = vec![0u8; plaintext.len().max(1)];
        let mut bytes_written = 0u32;
        let in_ptr = if plaintext.is_empty() {
            std::ptr::null()
        } else {
            plaintext.as_ptr()
        };
        let st = unsafe {
            BCryptEncrypt(
                gcm_key.key.0,
                in_ptr,
                pt_len,
                &mut auth_info as *mut _ as *mut c_void,
                std::ptr::null_mut(),
                0,
                ct.as_mut_ptr(),
                if plaintext.is_empty() { 0 } else { pt_len },
                &mut bytes_written,
                0,
            )
        };
        if st < 0 {
            return Err(format!("AES-256-GCM şifreleme başarısız: 0x{:08X}", st as u32));
        }
        ct.truncate(bytes_written as usize);
        Ok((ct, tag))
    }

    pub fn copy_file_shared_read(
        src: &Path,
        dst: &Path,
        max_bytes: u64,
        label: &str,
    ) -> Result<(), String> {
        let size_limit_err = || {
            let max_mb = max_bytes / (1024 * 1024);
            if max_mb > 0 {
                format!("{label} dosyası boyut sınırını aşıyor (en fazla {max_mb} MB).")
            } else {
                format!("{label} dosyası boyut sınırını aşıyor (en fazla {max_bytes} bayt).")
            }
        };
        let wide_src: Vec<u16> = src
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe {
            CreateFileW(
                wide_src.as_ptr(),
                GENERIC_READ,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null_mut(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                0,
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(format!(
                "{label} dosyası açılamadı (tarayıcı tarafından kilitli olabilir)."
            ));
        }
        let guard = HandleGuard(handle);
        let mut size_i64 = 0i64;
        if unsafe { GetFileSizeEx(guard.0, &mut size_i64) } == 0 || size_i64 < 0 {
            return Err(format!("{label} dosya boyutu okunamadı."));
        }
        if size_i64 as u64 > max_bytes {
            return Err(size_limit_err());
        }
        let mut out_file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dst)
            .map_err(|err| format!("Geçici kopya dosyası oluşturulamadı: {err}"))?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let mut read = 0u32;
            let ok = unsafe {
                ReadFile(
                    guard.0,
                    buf.as_mut_ptr(),
                    buf.len() as u32,
                    &mut read,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                return Err(format!("{label} dosyası okunamadı."));
            }
            if read == 0 {
                break;
            }
            total = total.saturating_add(read as u64);
            if total > max_bytes {
                return Err(size_limit_err());
            }
            out_file
                .write_all(&buf[..read as usize])
                .map_err(|err| format!("Geçici kopya dosyasına yazılamadı: {err}"))?;
        }
        out_file
            .flush()
            .map_err(|err| format!("Geçici kopya dosyası kaydedilemedi: {err}"))?;
        Ok(())
    }
}

#[cfg(not(windows))]
mod win_crypto {
    use std::path::Path;

    use super::ZeroizingVec;

    pub fn dpapi_unprotect_no_entropy(_ciphertext: &[u8]) -> Result<ZeroizingVec, String> {
        Err("Windows DPAPI yalnızca Windows üzerinde desteklenir.".to_string())
    }

    pub fn aes_256_gcm_decrypt_cng(
        _key: &[u8],
        _nonce: &[u8],
        _ciphertext: &[u8],
        _tag: &[u8],
    ) -> Result<ZeroizingVec, String> {
        Err("Windows CNG AES-256-GCM yalnızca Windows üzerinde desteklenir.".to_string())
    }

    pub fn copy_file_shared_read(
        _src: &Path,
        _dst: &Path,
        _max_bytes: u64,
        _label: &str,
    ) -> Result<(), String> {
        Err("Paylaşımlı dosya kopyalama yalnızca Windows üzerinde desteklenir.".to_string())
    }
}

/// Reads a copied Chrome / Edge `Login Data` SQLite database in read-only mode.
///
/// Security boundary: only standard user-level Windows DPAPI and CNG AES-256-GCM
/// (`v10` / `v11`) are used. Chrome 127+ App-Bound Encryption (`v20`) rows are
/// never bypassed — they are counted in `v20_protected_count` with an honest
/// Turkish warning directing the user to CSV import.
pub fn read_chrome_login_data_sqlite(
    db_path: &Path,
    master_key: Option<&[u8]>,
) -> Result<ChromePasswordImportOutcome, String> {
    read_chrome_login_data_sqlite_with_mode(db_path, master_key, false)
}

fn read_chrome_login_data_sqlite_with_mode(
    db_path: &Path,
    master_key: Option<&[u8]>,
    allow_wal_replay: bool,
) -> Result<ChromePasswordImportOutcome, String> {
    let flags = if allow_wal_replay {
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX
    };
    let conn = Connection::open_with_flags(db_path, flags)
        .map_err(|err| format!("Login Data veritabanı açılamadı: {err}"))?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(2000));

    let primary_sql = "SELECT origin_url, action_url, username_value, password_value, signon_realm FROM logins WHERE blacklisted_by_user = 0 LIMIT ?1";
    let fallback_sql = "SELECT origin_url, action_url, username_value, password_value, signon_realm FROM logins LIMIT ?1";

    let mut stmt = conn
        .prepare(primary_sql)
        .or_else(|_| conn.prepare(fallback_sql))
        .map_err(|err| format!("Login Data tablosu sorgulanamadı: {err}"))?;

    let mut rows = stmt
        .query([MAX_IMPORTED_PASSWORDS as i64])
        .map_err(|err| format!("Login Data satırları okunamadı: {err}"))?;

    let mut outcome = ChromePasswordImportOutcome::default();
    while let Some(row) = rows
        .next()
        .map_err(|err| format!("Login Data satırı çözülemedi: {err}"))?
    {
        let origin_url: String = row.get(0).unwrap_or_default();
        let action_url: String = row.get(1).unwrap_or_default();
        let username: String = row.get(2).unwrap_or_default();
        let raw_blob = ZeroizingVec::new(row.get::<_, Vec<u8>>(3).unwrap_or_default());
        let signon_realm: String = row.get(4).unwrap_or_default();

        let blob = raw_blob.as_slice();
        if blob.is_empty() {
            continue;
        }
        if blob.starts_with(b"v20") {
            outcome.v20_protected_count += 1;
            continue;
        }

        let plain_bytes = if blob.starts_with(b"v10") || blob.starts_with(b"v11") {
            let Some(key) = master_key.filter(|k| k.len() == 32) else {
                outcome.failed_count += 1;
                continue;
            };
            if blob.len() < 3 + 12 + 16 {
                outcome.failed_count += 1;
                continue;
            }
            let nonce = &blob[3..15];
            let ct = &blob[15..blob.len() - 16];
            let tag = &blob[blob.len() - 16..];
            match win_crypto::aes_256_gcm_decrypt_cng(key, nonce, ct, tag) {
                Ok(p) => p,
                Err(_) => {
                    outcome.failed_count += 1;
                    continue;
                }
            }
        } else {
            match win_crypto::dpapi_unprotect_no_entropy(blob) {
                Ok(p) => p,
                Err(_) => {
                    outcome.failed_count += 1;
                    continue;
                }
            }
        };

        let mut plain_copy = plain_bytes.as_slice().to_vec();
        let password = match String::from_utf8(plain_copy) {
            Ok(s) => s,
            Err(err) => {
                plain_copy = err.into_bytes();
                passwords::zeroize_bytes(&mut plain_copy);
                outcome.failed_count += 1;
                continue;
            }
        };
        if password.is_empty() {
            continue;
        }

        let chosen = [
            origin_url.trim(),
            action_url.trim(),
            signon_realm.trim(),
        ]
        .into_iter()
        .find_map(|raw| {
            let host = passwords::normalize_credential_host(raw)?;
            let url = if raw.contains("://") {
                raw.to_string()
            } else {
                format!("https://{raw}")
            };
            Some((host, url))
        });

        let Some((host, url)) = chosen else {
            let mut pw = password;
            unsafe {
                passwords::zeroize_bytes(pw.as_bytes_mut());
            }
            continue;
        };

        outcome.credentials.push(ImportedCredential {
            site_name: host.clone(),
            url,
            host,
            username: username.trim().to_string(),
            password,
            note: String::new(),
        });
    }

    if outcome.v20_protected_count > 0 {
        outcome.warning = Some(format!(
            "{} şifre Chrome App-Bound (v20) korumalı olduğu için doğrudan okunamadı. chrome://password-manager/settings üzerinden CSV dışa aktarıp 'CSV İçe Aktar' düğmesiyle aktarabilirsiniz.",
            outcome.v20_protected_count
        ));
    }

    Ok(outcome)
}

fn read_sqlite_via_shared_copy<T, F>(
    src: &Path,
    max_bytes: u64,
    label: &str,
    reader: F,
) -> Result<T, String>
where
    F: Fn(&Path, bool) -> Result<T, String>,
{
    let tmp_path = unique_temp_login_data_path();
    let _tmp_guard = TempFileGuard(tmp_path.clone());
    win_crypto::copy_file_shared_read(src, &tmp_path, max_bytes, label)?;

    let src_wal_path = sqlite_sidecar_path(src, "-wal");
    let tmp_wal_path = sqlite_sidecar_path(&tmp_path, "-wal");
    let tmp_shm_path = sqlite_sidecar_path(&tmp_path, "-shm");
    let mut has_wal = false;
    if src_wal_path.is_file() {
        // Gracefully ignore WAL copy failure (source browser may checkpoint/remove it mid-read).
        if win_crypto::copy_file_shared_read(&src_wal_path, &tmp_wal_path, max_bytes, label).is_ok()
        {
            has_wal = true;
        } else {
            let _ = std::fs::remove_file(&tmp_wal_path);
        }
    }
    let primary = reader(&tmp_path, has_wal);
    if primary.is_err() && has_wal {
        // Fallback: delete potentially inconsistent copied WAL/SHM and retry read-only against base DB.
        let _ = std::fs::remove_file(&tmp_wal_path);
        let _ = std::fs::remove_file(&tmp_shm_path);
        return reader(&tmp_path, false);
    }
    primary
}

fn read_login_db_via_shared_copy(
    src: &Path,
    master_key: Option<&[u8]>,
) -> Result<ChromePasswordImportOutcome, String> {
    read_sqlite_via_shared_copy(src, MAX_LOGIN_DATA_BYTES, "Login Data", |tmp, wal| {
        read_chrome_login_data_sqlite_with_mode(tmp, master_key, wal)
    })
}

/// Reads Firefox `places.sqlite` bookmarks (`moz_bookmarks` JOIN `moz_places`) in read-only mode,
/// reconstructing nested folder hierarchies (`"Parent / Child"`) and canonicalizing URLs.
pub fn read_firefox_bookmarks_sqlite(db_path: &Path) -> Result<Vec<ImportedBookmark>, String> {
    read_firefox_bookmarks_sqlite_with_mode(db_path, false)
}

fn read_firefox_bookmarks_sqlite_with_mode(
    db_path: &Path,
    allow_wal_replay: bool,
) -> Result<Vec<ImportedBookmark>, String> {
    let flags = if allow_wal_replay {
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX
    } else {
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX
    };
    let conn = Connection::open_with_flags(db_path, flags)
        .map_err(|err| format!("Firefox places.sqlite açılamadı: {err}"))?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(2000));

    // Load folder hierarchy map: id -> (parent_id, title).
    let mut folders: std::collections::HashMap<i64, (i64, String)> =
        std::collections::HashMap::new();
    {
        let mut fstmt = conn
            .prepare("SELECT id, parent, COALESCE(title, '') FROM moz_bookmarks WHERE type = 2")
            .map_err(|err| format!("Firefox yer imi klasörleri okunamadı: {err}"))?;
        let frows = fstmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|err| format!("Firefox yer imi klasörleri sorgulanamadı: {err}"))?;
        for r in frows.flatten() {
            folders.insert(r.0, (r.1, r.2));
        }
    }

    let resolve_folder = |start_parent: i64| -> String {
        let mut chain = Vec::new();
        let mut cur = start_parent;
        let mut visited = std::collections::HashSet::new();
        while cur > 0 && visited.insert(cur) && chain.len() < 32 {
            let Some((parent, name)) = folders.get(&cur) else {
                break;
            };
            let trimmed = name.trim();
            if !trimmed.is_empty() && !is_firefox_root_folder(trimmed) {
                chain.push(trimmed.to_string());
            }
            cur = *parent;
        }
        chain.reverse();
        format_folder_hierarchy(&chain)
    };

    let mut stmt = conn
        .prepare(
            "SELECT p.url, COALESCE(NULLIF(b.title, ''), NULLIF(p.title, ''), ''), b.parent
             FROM moz_bookmarks b
             JOIN moz_places p ON b.fk = p.id
             WHERE b.type = 1
             ORDER BY b.dateAdded DESC, b.id DESC
             LIMIT ?1",
        )
        .map_err(|err| format!("Firefox yer imleri sorgulanamadı: {err}"))?;

    let mut rows = stmt
        .query([MAX_IMPORTED_BOOKMARKS as i64])
        .map_err(|err| format!("Firefox yer imleri okunamadı: {err}"))?;

    let mut out = Vec::new();
    let mut seen_urls = std::collections::HashSet::new();
    while let Some(row) = rows
        .next()
        .map_err(|err| format!("Firefox yer imi satırı okunamadı: {err}"))?
    {
        let raw_url: String = row.get(0).unwrap_or_default();
        let raw_title: String = row.get(1).unwrap_or_default();
        let parent_id: i64 = row.get(2).unwrap_or(0);
        let Some(canonical_url) = canonicalize_bookmark_url(&raw_url) else {
            continue;
        };
        if !seen_urls.insert(canonical_url.clone()) {
            continue;
        }
        let title = if raw_title.trim().is_empty() {
            canonical_url.clone()
        } else {
            raw_title.trim().to_string()
        };
        let group_name = resolve_folder(parent_id);
        out.push(ImportedBookmark {
            url: canonical_url,
            title,
            group_name,
        });
    }
    Ok(out)
}

fn is_firefox_root_folder(raw: &str) -> bool {
    let folded = fold_tr_unicode(raw.trim());
    is_boilerplate_folder(&folded)
        || matches!(
            folded.as_str(),
            "menu"
                | "toolbar"
                | "unfiled"
                | "mobile"
                | "root"
                | "places"
                | "tags"
                | "bookmarks toolbar"
                | "yer imleri menüsü"
                | "yer imleri araç çubuğu"
                | "yer işaretleri menüsü"
                | "yer işaretleri araç çubuğu"
        )
}

fn read_firefox_bookmarks_via_shared_copy(src: &Path) -> Result<Vec<ImportedBookmark>, String> {
    read_sqlite_via_shared_copy(
        src,
        MAX_FIREFOX_PLACES_BYTES,
        "Firefox places.sqlite",
        read_firefox_bookmarks_sqlite_with_mode,
    )
}

fn merge_bookmarks_dedup(
    dst: &mut Vec<ImportedBookmark>,
    incoming: Vec<ImportedBookmark>,
    seen_urls: &mut std::collections::HashSet<String>,
) {
    for mut item in incoming {
        if dst.len() >= MAX_IMPORTED_BOOKMARKS {
            break;
        }
        let Some(canonical) = canonicalize_bookmark_url(&item.url) else {
            continue;
        };
        item.url = canonical;
        if seen_urls.insert(item.url.clone()) {
            dst.push(item);
        }
    }
}

fn merge_password_outcomes(
    dst: &mut ChromePasswordImportOutcome,
    mut src: ChromePasswordImportOutcome,
    seen_creds: &mut ZeroizingCredSet,
) {
    dst.v20_protected_count = dst
        .v20_protected_count
        .saturating_add(src.v20_protected_count);
    dst.failed_count = dst.failed_count.saturating_add(src.failed_count);
    for mut cred in src.credentials.drain(..) {
        if dst.credentials.len() >= MAX_IMPORTED_PASSWORDS {
            zeroize_imported_credential(&mut cred);
            continue;
        }
        if seen_creds.insert(
            cred.host.clone(),
            cred.username.clone(),
            cred.password.clone(),
        ) {
            dst.credentials.push(cred);
        } else {
            zeroize_imported_credential(&mut cred);
        }
    }
}

fn v20_warning_message(count: usize) -> String {
    format!(
        "{count} şifre Chrome'un App-Bound (v20) koruması nedeniyle doğrudan okunamadı. Chrome'da chrome://password-manager/settings sayfasından CSV dışa aktarıp 'Şifre CSV'si İçe Aktar' düğmesiyle aktarabilirsiniz."
    )
}

fn failed_password_warning_message(count: usize) -> String {
    format!(
        "{count} şifre kaydı çözülemedi (farklı kullanıcı oturumu veya desteklenmeyen şifreleme biçimi)."
    )
}

fn format_bundle_profile_name(profile: &ChromeProfileDir) -> String {
    if profile.profile_name != profile.dir_name {
        format!("{} ({})", profile.profile_name, profile.dir_name)
    } else {
        profile.dir_name.clone()
    }
}

/// Imports Settings, Bookmarks, and Passwords according to a validated UI selection:
/// `None` / `Some("")` picks the richest profile, `Some("__all__")` merges all detected
/// Chromium profiles across browsers, and any other string must exactly match a
/// discovered profile's `id` (arbitrary filesystem paths are never accepted).
pub fn import_from_chrome_selection(
    profile_id: Option<&str>,
) -> Result<ChromeAllImportBundle, String> {
    let local = std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let roaming = std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    if local.is_none() && roaming.is_none() {
        return Err("LOCALAPPDATA veya APPDATA ortam değişkeni bulunamadı.".to_string());
    }
    import_from_chrome_selection_in_roots(local.as_deref(), roaming.as_deref(), profile_id)
}

pub fn import_from_chrome_selection_in_base(
    local_app_data: &Path,
    profile_id: Option<&str>,
) -> Result<ChromeAllImportBundle, String> {
    import_from_chrome_selection_in_roots(Some(local_app_data), None, profile_id)
}

pub fn import_from_chrome_selection_in_roots(
    local_app_data: Option<&Path>,
    roaming_app_data: Option<&Path>,
    profile_id: Option<&str>,
) -> Result<ChromeAllImportBundle, String> {
    let profiles = detect_all_chrome_profiles_in_optional_roots(local_app_data, roaming_app_data);
    if profiles.is_empty() {
        return Err("Bilgisayarda otomatik desteklenen bir Chromium profili bulunamadı.".to_string());
    }
    match profile_id.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(import_all_from_chrome_profile(&profiles[0])),
        Some(ALL_PROFILES_ID) => {
            if profiles.len() == 1 {
                return Ok(import_all_from_chrome_profile(&profiles[0]));
            }
            let selected: Vec<&ChromeProfileDir> = profiles.iter().collect();
            let has_multi_browser = profiles
                .iter()
                .any(|p| p.browser_name != profiles[0].browser_name);
            let label = if has_multi_browser {
                "Chromium Tarayıcıları"
            } else {
                profiles[0].browser_name
            };
            Ok(import_and_merge_chrome_profiles(label, &selected))
        }
        Some(exact_id) => {
            let profile = profiles
                .iter()
                .find(|p| p.id == exact_id)
                .ok_or_else(|| "Seçilen tarayıcı profili bulunamadı.".to_string())?;
            Ok(import_all_from_chrome_profile(profile))
        }
    }
}

fn import_and_merge_chrome_profiles(
    browser_name: &'static str,
    profiles: &[&ChromeProfileDir],
) -> ChromeAllImportBundle {
    let mut merged_settings: Option<ImportedChromeSettings> = None;
    let mut merged_bookmarks = Vec::new();
    let mut seen_urls = std::collections::HashSet::new();
    let mut merged_passwords = ChromePasswordImportOutcome::default();
    let mut seen_creds = ZeroizingCredSet::new();
    let mut warnings = Vec::new();
    let mut any_bm_found = false;
    let mut any_pw_found = false;

    for profile in profiles {
        if (profile.browser_name == "Firefox"
            && is_non_empty_file(&profile.profile_dir.join("places.sqlite")))
            || BOOKMARK_MARKER_FILES
                .iter()
                .any(|name| is_non_empty_file(&profile.profile_dir.join(name)))
        {
            any_bm_found = true;
        }
        if PASSWORD_MARKER_FILES
            .iter()
            .any(|name| is_non_empty_file(&profile.profile_dir.join(name)))
        {
            any_pw_found = true;
        }
        let mut bundle = import_all_from_chrome_profile(profile);
        if merged_settings.is_none() {
            merged_settings = bundle.settings.take();
        }
        if !bundle.bookmarks.is_empty() {
            any_bm_found = true;
            merge_bookmarks_dedup(
                &mut merged_bookmarks,
                std::mem::take(&mut bundle.bookmarks),
                &mut seen_urls,
            );
        }
        merge_password_outcomes(
            &mut merged_passwords,
            std::mem::take(&mut bundle.passwords),
            &mut seen_creds,
        );
        for w in bundle.warnings.drain(..) {
            if w == "Bookmarks dosyası bulunamadı."
                || w == "Login Data dosyası bulunamadı."
                || w == "Preferences dosyası bulunamadı."
                || w.contains("App-Bound (v20)")
                || w.contains("çözülemedi (farklı kullanıcı oturumu")
            {
                continue;
            }
            warnings.push(format!("[{} · {}] {w}", profile.browser_name, profile.dir_name));
        }
    }

    if !any_bm_found {
        warnings.push("Bookmarks dosyası bulunamadı.".to_string());
    }
    if !any_pw_found {
        warnings.push("Login Data dosyası bulunamadı.".to_string());
    }
    if merged_passwords.v20_protected_count > 0 {
        let w = v20_warning_message(merged_passwords.v20_protected_count);
        merged_passwords.warning = Some(w.clone());
        warnings.push(w);
    }
    if merged_passwords.failed_count > 0 {
        warnings.push(failed_password_warning_message(
            merged_passwords.failed_count,
        ));
    }

    ChromeAllImportBundle {
        browser_name,
        profile_name: format!("Tüm Profiller ({} profil)", profiles.len()),
        settings: merged_settings,
        bookmarks: merged_bookmarks,
        passwords: merged_passwords,
        warnings,
    }
}

#[derive(Debug, Clone)]
pub struct BookmarksAutoImportOutcome {
    pub source_label: String,
    pub bookmarks: Vec<ImportedBookmark>,
    pub found_any_file: bool,
    pub scanned_profiles: Vec<String>,
    pub warnings: Vec<String>,
}

/// Imports bookmarks according to `#chromeProfileSelect` (`None`, `Some("__all__")`, or exact
/// discovered profile `id`) for background-thread execution without blocking the UI thread.
pub fn import_bookmarks_from_selection(
    profile_id: Option<&str>,
) -> Result<BookmarksAutoImportOutcome, String> {
    let profiles = detect_all_chrome_profiles();
    import_bookmarks_from_detected_profiles(&profiles, profile_id)
}

pub fn import_bookmarks_from_detected_profiles(
    profiles: &[ChromeProfileDir],
    profile_id: Option<&str>,
) -> Result<BookmarksAutoImportOutcome, String> {
    let scanned_profiles: Vec<String> = profiles.iter().map(|p| p.display_label()).collect();
    if profiles.is_empty() {
        return Ok(BookmarksAutoImportOutcome {
            source_label: String::new(),
            bookmarks: Vec::new(),
            found_any_file: false,
            scanned_profiles,
            warnings: Vec::new(),
        });
    }

    let selected: Vec<&ChromeProfileDir> = match profile_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(ALL_PROFILES_ID) => profiles.iter().filter(|p| p.has_bookmarks).collect(),
        Some(exact_id) => {
            let found = profiles
                .iter()
                .find(|p| p.id == exact_id)
                .ok_or_else(|| "Seçilen tarayıcı profili bulunamadı.".to_string())?;
            vec![found]
        }
        None => profiles.iter().filter(|p| p.has_bookmarks).collect(),
    };

    let merge_all = matches!(
        profile_id.map(str::trim),
        Some(ALL_PROFILES_ID)
    );

    let mut merged = Vec::new();
    let mut seen_urls = std::collections::HashSet::new();
    let mut found_any_file = false;
    let mut warnings = Vec::new();
    let mut source_label = String::new();
    let mut merged_profile_count = 0usize;

    for profile in &selected {
        let (items, read_any, bm_warnings) = import_bookmarks_from_profile(profile);
        if read_any {
            found_any_file = true;
        }
        for w in bm_warnings {
            warnings.push(format!("{} ({}): {w}", profile.browser_name, profile.profile_name));
        }
        if !items.is_empty() {
            if merge_all {
                merge_bookmarks_dedup(&mut merged, items, &mut seen_urls);
                merged_profile_count += 1;
            } else {
                source_label = format!("{} ({})", profile.browser_name, profile.profile_name);
                merge_bookmarks_dedup(&mut merged, items, &mut seen_urls);
                break;
            }
        }
    }

    if merge_all && !merged.is_empty() {
        source_label = format!("Tüm Profiller ({merged_profile_count} profil)");
    }

    Ok(BookmarksAutoImportOutcome {
        source_label,
        bookmarks: merged,
        found_any_file,
        scanned_profiles,
        warnings,
    })
}

fn load_chrome_bookmark_pair(
    profile_dir: &Path,
    primary: (&str, &str),
    backup: (&str, &str),
    bookmarks: &mut Vec<ImportedBookmark>,
    seen_urls: &mut std::collections::HashSet<String>,
    read_any: &mut bool,
    warnings: &mut Vec<String>,
) {
    let primary_path = profile_dir.join(primary.0);
    let mut loaded_primary = false;
    if is_non_empty_file(&primary_path) {
        *read_any = true;
        match read_file_bounded_utf8(&primary_path, MAX_CHROME_JSON_BYTES)
            .and_then(|raw| parse_chrome_bookmarks_json(&raw))
        {
            Ok(items) => {
                merge_bookmarks_dedup(bookmarks, items, seen_urls);
                loaded_primary = true;
            }
            Err(err) => warnings.push(format!("{} okunamadı: {err}", primary.1)),
        }
    }
    let backup_path = profile_dir.join(backup.0);
    if !loaded_primary && is_non_empty_file(&backup_path) {
        *read_any = true;
        match read_file_bounded_utf8(&backup_path, MAX_CHROME_JSON_BYTES)
            .and_then(|raw| parse_chrome_bookmarks_json(&raw))
        {
            Ok(items) => merge_bookmarks_dedup(bookmarks, items, seen_urls),
            Err(err) => warnings.push(format!("{} okunamadı: {err}", backup.1)),
        }
    }
}

/// Reads bookmarks from a Chrome/Edge/Firefox profile directory (`Bookmarks`, falling back
/// to `Bookmarks.bak`, plus merging `Account Bookmarks` when present, or Firefox `places.sqlite`).
/// Returns `(bookmarks, found_any_bookmark_file, warnings)`.
pub fn import_bookmarks_from_profile(
    profile: &ChromeProfileDir,
) -> (Vec<ImportedBookmark>, bool, Vec<String>) {
    if profile.browser_name == "Firefox" {
        let places = profile.profile_dir.join("places.sqlite");
        if is_non_empty_file(&places) {
            return match read_firefox_bookmarks_via_shared_copy(&places) {
                Ok(items) => (items, true, Vec::new()),
                Err(err) => (Vec::new(), true, vec![format!("Firefox yer imleri okunamadı: {err}")]),
            };
        }
        return (Vec::new(), false, Vec::new());
    }

    let mut bookmarks = Vec::new();
    let mut seen_urls = std::collections::HashSet::new();
    let mut read_any_bm_file = false;
    let mut warnings = Vec::new();

    load_chrome_bookmark_pair(
        &profile.profile_dir,
        ("Bookmarks", "Yer imleri"),
        ("Bookmarks.bak", "Yer imleri (Bookmarks.bak)"),
        &mut bookmarks,
        &mut seen_urls,
        &mut read_any_bm_file,
        &mut warnings,
    );
    load_chrome_bookmark_pair(
        &profile.profile_dir,
        ("Account Bookmarks", "Hesap yer imleri (Account Bookmarks)"),
        (
            "Account Bookmarks.bak",
            "Hesap yer imleri (Account Bookmarks.bak)",
        ),
        &mut bookmarks,
        &mut seen_urls,
        &mut read_any_bm_file,
        &mut warnings,
    );
    (bookmarks, read_any_bm_file, warnings)
}

/// Imports Settings (`Preferences`), Bookmarks (`Bookmarks`, falling back to
/// `Bookmarks.bak`, plus `Account Bookmarks` when present), and Passwords
/// (`Local State` + both `Login Data` and `Login Data For Account`, including
/// WAL sidecars) from a detected Chrome/Edge profile directory.
/// Individual missing/unreadable files record Turkish warnings instead of aborting.
pub fn import_all_from_chrome_profile(profile: &ChromeProfileDir) -> ChromeAllImportBundle {
    if profile.browser_name == "Firefox" {
        let (bookmarks, read_any_bm_file, mut warnings) = import_bookmarks_from_profile(profile);
        if !read_any_bm_file {
            warnings.push("Firefox places.sqlite dosyası bulunamadı.".to_string());
        }
        return ChromeAllImportBundle {
            browser_name: profile.browser_name,
            profile_name: format_bundle_profile_name(profile),
            settings: None,
            bookmarks,
            passwords: ChromePasswordImportOutcome::default(),
            warnings,
        };
    }

    let mut warnings = Vec::new();

    // 1. Preferences
    let prefs_path = profile.profile_dir.join("Preferences");
    let settings = if prefs_path.is_file() {
        match read_file_bounded_utf8(&prefs_path, MAX_CHROME_JSON_BYTES)
            .and_then(|raw| parse_chrome_preferences_json(&raw))
        {
            Ok(parsed) => Some(parsed),
            Err(err) => {
                warnings.push(format!("Ayarlar okunamadı: {err}"));
                None
            }
        }
    } else {
        warnings.push("Preferences dosyası bulunamadı.".to_string());
        None
    };

    // 2. Bookmarks (Bookmarks, fallback Bookmarks.bak, plus Account Bookmarks)
    let (bookmarks, read_any_bm_file, bm_warnings) = import_bookmarks_from_profile(profile);
    warnings.extend(bm_warnings);
    if !read_any_bm_file {
        warnings.push("Bookmarks dosyası bulunamadı.".to_string());
    }

    // 3. Passwords (Local State master key + Login Data & Login Data For Account + WAL sidecar)
    let existing_login_dbs: Vec<(&str, PathBuf)> = PASSWORD_MARKER_FILES
        .iter()
        .filter_map(|name| {
            let p = profile.profile_dir.join(name);
            is_non_empty_file(&p).then_some((*name, p))
        })
        .collect();

    let mut passwords = ChromePasswordImportOutcome::default();
    if existing_login_dbs.is_empty() {
        warnings.push("Login Data dosyası bulunamadı.".to_string());
    } else {
        let local_state_path = profile.user_data_dir.join("Local State");
        let master_key: Option<ZeroizingVec> = if local_state_path.is_file() {
            match read_file_bounded_utf8(&local_state_path, MAX_CHROME_JSON_BYTES)
                .and_then(|raw| parse_chrome_local_state_dpapi_blob(&raw))
                .and_then(|dpapi_blob| {
                    let dpapi_guard = ZeroizingVec::new(dpapi_blob);
                    win_crypto::dpapi_unprotect_no_entropy(dpapi_guard.as_slice())
                }) {
                Ok(key) => Some(key),
                Err(err) => {
                    warnings.push(format!("Local State anahtarı çözülemedi: {err}"));
                    None
                }
            }
        } else {
            warnings.push(
                "Local State dosyası bulunamadı; yalnızca eski DPAPI şifreleri denenebilir."
                    .to_string(),
            );
            None
        };

        let mut seen_creds = ZeroizingCredSet::new();
        for (db_label, db_path) in existing_login_dbs {
            match read_login_db_via_shared_copy(
                &db_path,
                master_key.as_ref().map(ZeroizingVec::as_slice),
            ) {
                Ok(outcome) => {
                    merge_password_outcomes(&mut passwords, outcome, &mut seen_creds);
                }
                Err(err) => {
                    warnings.push(format!("Şifreler ({db_label}) okunamadı: {err}"));
                }
            }
        }

        if passwords.v20_protected_count > 0 {
            let w = v20_warning_message(passwords.v20_protected_count);
            passwords.warning = Some(w.clone());
            warnings.push(w);
        }
        if passwords.failed_count > 0 {
            warnings.push(failed_password_warning_message(passwords.failed_count));
        }
    }

    ChromeAllImportBundle {
        browser_name: profile.browser_name,
        profile_name: format_bundle_profile_name(profile),
        settings,
        bookmarks,
        passwords,
        warnings,
    }
}

fn is_transient_sharing_error(err: &std::io::Error) -> bool {
    err.kind() == std::io::ErrorKind::PermissionDenied
        || matches!(err.raw_os_error(), Some(32) | Some(33))
}

fn read_file_bounded_utf8(path: &Path, max_bytes: u64) -> Result<String, String> {
    let mut last_err = String::new();
    for attempt in 0..FILE_READ_RETRY_ATTEMPTS {
        match std::fs::File::open(path) {
            Ok(file) => {
                let mut buf = Vec::new();
                match file.take(max_bytes.saturating_add(1)).read_to_end(&mut buf) {
                    Ok(_) => {
                        if buf.len() as u64 > max_bytes {
                            passwords::zeroize_bytes(&mut buf);
                            return Err("Dosya boyut sınırını aşıyor (en fazla 20 MB).".to_string());
                        }
                        return String::from_utf8(buf).map_err(|err| {
                            let mut invalid = err.into_bytes();
                            passwords::zeroize_bytes(&mut invalid);
                            "Dosya geçerli UTF-8 kodlamasında değil.".to_string()
                        });
                    }
                    Err(err) => {
                        passwords::zeroize_bytes(&mut buf);
                        if attempt + 1 < FILE_READ_RETRY_ATTEMPTS && is_transient_sharing_error(&err) {
                            std::thread::sleep(std::time::Duration::from_millis(
                                FILE_READ_RETRY_BACKOFF_MS,
                            ));
                            continue;
                        }
                        return Err(format!("Dosya okunamadı: {err}"));
                    }
                }
            }
            Err(err) => {
                if attempt + 1 < FILE_READ_RETRY_ATTEMPTS && is_transient_sharing_error(&err) {
                    std::thread::sleep(std::time::Duration::from_millis(
                        FILE_READ_RETRY_BACKOFF_MS,
                    ));
                    continue;
                }
                last_err = format!("Dosya açılamadı: {err}");
                break;
            }
        }
    }
    Err(last_err)
}

fn unique_temp_login_data_path() -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "anvil_chrome_login_{}_{nanos}_{seq}.sqlite",
        std::process::id()
    ))
}

/// Exports grouped bookmarks in standard Netscape Bookmark HTML format, properly
/// HTML-escaped and round-trippable by [`parse_netscape_bookmarks_html`].
pub fn export_netscape_bookmarks_html(bookmarks: &[Bookmark]) -> String {
    let mut root_items: Vec<&Bookmark> = Vec::new();
    let mut groups: Vec<(String, Vec<&Bookmark>)> = Vec::new();

    for bm in bookmarks {
        let group = bm.group_name.trim();
        if group.is_empty() || group == DEFAULT_BOOKMARK_GROUP || is_boilerplate_folder(group) {
            root_items.push(bm);
        } else if let Some((_, items)) = groups.iter_mut().find(|(name, _)| name == group) {
            items.push(bm);
        } else {
            groups.push((group.to_string(), vec![bm]));
        }
    }

    let mut out = String::new();
    out.push_str("<!DOCTYPE NETSCAPE-Bookmark-file-1>\n");
    out.push_str("<!-- This is an automatically generated file.\n");
    out.push_str("     It will be read and overwritten.\n");
    out.push_str("     DO NOT EDIT! -->\n");
    out.push_str("<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n");
    out.push_str("<TITLE>Bookmarks</TITLE>\n");
    out.push_str("<H1>Bookmarks</H1>\n");
    out.push_str("<DL><p>\n");

    for bm in root_items {
        let add_date = (bm.created_ms.max(0)) / 1000;
        out.push_str(&format!(
            "    <DT><A HREF=\"{}\" ADD_DATE=\"{add_date}\">{}</A>\n",
            escape_html(&bm.url),
            escape_html(&bm.title),
        ));
    }

    for (group_name, items) in groups {
        out.push_str(&format!(
            "    <DT><H3>{}</H3>\n    <DL><p>\n",
            escape_html(&group_name),
        ));
        for bm in items {
            let add_date = (bm.created_ms.max(0)) / 1000;
            out.push_str(&format!(
                "        <DT><A HREF=\"{}\" ADD_DATE=\"{add_date}\">{}</A>\n",
                escape_html(&bm.url),
                escape_html(&bm.title),
            ));
        }
        out.push_str("    </DL><p>\n");
    }

    out.push_str("</DL><p>\n");
    out
}

fn is_boilerplate_folder(raw: &str) -> bool {
    let folded = fold_tr_unicode(raw.trim());
    matches!(
        folded.as_str(),
        "" | "bookmarks bar"
            | "bookmark bar"
            | "bookmarks"
            | "bookmarks menu"
            | "other bookmarks"
            | "mobile bookmarks"
            | "synced bookmarks"
            | "unsorted bookmarks"
            | "favorites bar"
            | "other favorites"
            | "yer işaretleri çubuğu"
            | "yer imleri çubuğu"
            | "yer işaretleri"
            | "yer imleri"
            | "diğer yer işaretleri"
            | "diğer yer imleri"
            | "mobil yer işaretleri"
            | "mobil yer imleri"
            | "sık kullanılanlar çubuğu"
            | "diğer sık kullanılanlar"
    )
}

fn is_http_or_https(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    url::Url::parse(trimmed).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https") && u.host_str().is_some()
    })
}

fn find_tag_close(s: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (i, b) in s.bytes().enumerate() {
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'>' => return Some(i),
            _ => {}
        }
    }
    None
}

fn read_until_closing_tag<'a>(input: &'a str, start: usize, tag_name: &str) -> (&'a str, usize) {
    let mut pos = start;
    while pos < input.len() {
        let Some(rel_lt) = input[pos..].find('<') else {
            return (&input[start..], input.len());
        };
        let lt = pos + rel_lt;
        if input[lt..].starts_with("</") {
            let name_start = lt + 2;
            let name_end = input[name_start..]
                .find(|c: char| c.is_ascii_whitespace() || c == '>')
                .map(|r| name_start + r)
                .unwrap_or(input.len());
            let close_name = &input[name_start..name_end];
            if close_name.eq_ignore_ascii_case(tag_name) {
                let after = input[name_end..]
                    .find('>')
                    .map(|r| name_end + r + 1)
                    .unwrap_or(input.len());
                return (&input[start..lt], after);
            }
            if close_name.eq_ignore_ascii_case("dl") {
                return (&input[start..lt], lt);
            }
        } else {
            let name_start = lt + 1;
            let name_end = input[name_start..]
                .find(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/'))
                .map(|r| name_start + r)
                .unwrap_or(input.len());
            let next_tag = &input[name_start..name_end];
            if ["dt", "dl", "a", "h3", "p"]
                .iter()
                .any(|&b| next_tag.eq_ignore_ascii_case(b))
            {
                return (&input[start..lt], lt);
            }
        }
        pos = lt + 1;
    }
    (&input[start..], input.len())
}

fn extract_html_attr<'a>(attrs: &'a str, target_name: &str) -> Option<&'a str> {
    let bytes = attrs.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let name = &attrs[name_start..i];
        if name.is_empty() {
            if i < bytes.len() {
                i += 1;
            }
            continue;
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1; // skip '='
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let value = if bytes[i] == b'"' || bytes[i] == b'\'' {
            let q = bytes[i];
            i += 1;
            let val_start = i;
            while i < bytes.len() && bytes[i] != q {
                i += 1;
            }
            let slice = &attrs[val_start..i];
            if i < bytes.len() {
                i += 1;
            }
            slice
        } else {
            let val_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            &attrs[val_start..i]
        };

        if name.eq_ignore_ascii_case(target_name) {
            return Some(value);
        }
    }
    None
}

fn decode_html_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after_amp = &rest[amp + 1..];
        if let Some(semi) = after_amp.find(';').filter(|&idx| idx <= 12) {
            let entity = &after_amp[..semi];
            if let Some(decoded) = resolve_entity(entity) {
                out.push_str(decoded);
                rest = &after_amp[semi + 1..];
                continue;
            }
            if let Some(ch) = resolve_numeric_entity(entity) {
                out.push(ch);
                rest = &after_amp[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after_amp;
    }
    out.push_str(rest);
    out
}

fn resolve_entity(entity: &str) -> Option<&'static str> {
    match entity {
        "amp" => Some("&"),
        "lt" => Some("<"),
        "gt" => Some(">"),
        "quot" => Some("\""),
        "apos" => Some("'"),
        _ => None,
    }
}

fn resolve_numeric_entity(entity: &str) -> Option<char> {
    let num = entity.strip_prefix('#')?;
    let code = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
        u32::from_str_radix(hex, 16).ok()?
    } else {
        num.parse::<u32>().ok()?
    };
    char::from_u32(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_netscape_html_with_nested_folders_entities_and_scheme_filter() {
        let html = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<META HTTP-EQUIV="Content-Type" CONTENT="text/html; charset=UTF-8">
<DL><p>
    <DT><H3 PERSONAL_TOOLBAR_FOLDER="true">Yer İşaretleri Çubuğu</H3>
    <DL><p>
        <DT><A HREF="https://example.com/?a=1&amp;b=2">Root &lt;Site&gt; &quot;Test&quot; &#39;1&#39; &#x27;2&#x27;</A>
        <DT><A HREF="javascript:alert(1)">Evil JS</A>
        <DT><A HREF="data:text/html,hi">Evil Data</A>
        <DT><A HREF="chrome://settings">Chrome Internal</A>
        <DT><H3>Geliştirme</H3>
        <DL><p>
            <DT><A HREF="https://doc.rust-lang.org/">Rust Kitabı</A>
            <DT><H3>Araçlar</H3>
            <DL><p>
                <DT><A HREF="http://localhost:3000/app">Local Dev</A>
            </DL><p>
        </DL><p>
    </DL><p>
    <DT><H3>Other bookmarks</H3>
    <DL><p>
        <DT><A HREF="https://www.wikipedia.org/">Vikipedi</A>
    </DL><p>
</DL><p>"#;

        let items = parse_netscape_bookmarks_html(html);
        assert_eq!(items.len(), 4);

        assert_eq!(items[0].url, "https://example.com/?a=1&b=2");
        assert_eq!(items[0].title, "Root <Site> \"Test\" '1' '2'");
        assert_eq!(items[0].group_name, "Genel");

        assert_eq!(items[1].url, "https://doc.rust-lang.org/");
        assert_eq!(items[1].title, "Rust Kitabı");
        assert_eq!(items[1].group_name, "Geliştirme");

        assert_eq!(items[2].url, "http://localhost:3000/app");
        assert_eq!(items[2].title, "Local Dev");
        assert_eq!(items[2].group_name, "Geliştirme / Araçlar");

        assert_eq!(items[3].url, "https://www.wikipedia.org/");
        assert_eq!(items[3].title, "Vikipedi");
        assert_eq!(items[3].group_name, "Genel");
    }

    #[test]
    fn parses_chrome_bookmarks_json_recursively_and_rejects_bad_schemes() {
        let json = r#"{
            "roots": {
                "bookmark_bar": {
                    "type": "folder",
                    "name": "Bookmarks bar",
                    "children": [
                        { "type": "url", "name": "Google", "url": "https://www.google.com/" },
                        { "type": "url", "name": "Bad", "url": "javascript:void(0)" },
                        {
                            "type": "folder",
                            "name": "Video / Flow",
                            "children": [
                                { "type": "url", "name": "Flow", "url": "https://labs.google/fx/tools/flow" },
                                {
                                    "type": "folder",
                                    "name": "Eğitim",
                                    "children": [
                                        { "type": "url", "name": "", "url": "https://example.edu/course" }
                                    ]
                                }
                            ]
                        }
                    ]
                },
                "other": {
                    "type": "folder",
                    "name": "Diğer yer işaretleri",
                    "children": [
                        { "type": "url", "name": "Haber", "url": "http://haber.example.tr/" }
                    ]
                },
                "synced": {
                    "type": "folder",
                    "name": "Mobile bookmarks",
                    "children": [
                        { "type": "url", "name": "File", "url": "file:///C:/secret.txt" },
                        { "type": "url", "name": "Docs", "url": "https://docs.rs/" }
                    ]
                }
            }
        }"#;

        let items = parse_chrome_bookmarks_json(json).expect("JSON should parse");
        assert_eq!(items.len(), 5);
        assert_eq!(items[0].group_name, "Genel");
        assert_eq!(items[0].url, "https://www.google.com/");
        assert_eq!(items[1].group_name, "Video / Flow");
        assert_eq!(items[2].group_name, "Video / Flow / Eğitim");
        assert_eq!(items[2].title, "https://example.edu/course");
        assert_eq!(items[3].group_name, "Genel");
        assert_eq!(items[4].group_name, "Genel");

        assert!(parse_chrome_bookmarks_json("{invalid").is_err());
        assert!(parse_chrome_bookmarks_json("{}").is_err());
    }

    #[test]
    fn html_export_and_import_roundtrip_and_cap_enforced() {
        let bookmarks = vec![
            Bookmark {
                id: 1,
                url: "https://example.com/?x=1&y=2".to_string(),
                title: "A <B> & \"C\" 'D'".to_string(),
                group_name: "Genel".to_string(),
                created_ms: 1_700_000_000_000,
            },
            Bookmark {
                id: 2,
                url: "https://rust-lang.org/".to_string(),
                title: "Rust".to_string(),
                group_name: "Kod & Araçlar".to_string(),
                created_ms: 1_700_000_001_000,
            },
            Bookmark {
                id: 3,
                url: "https://docs.rs/".to_string(),
                title: "Docs.rs".to_string(),
                group_name: "Kod & Araçlar".to_string(),
                created_ms: 1_700_000_002_000,
            },
        ];

        let html = export_netscape_bookmarks_html(&bookmarks);
        assert!(html.contains("&amp;y=2"));
        assert!(!html.contains("A <B>"));
        let imported = parse_netscape_bookmarks_html(&html);
        assert_eq!(imported.len(), 3);
        for (orig, imp) in bookmarks.iter().zip(imported.iter()) {
            assert_eq!(imp.url, orig.url);
            assert_eq!(imp.title, orig.title);
            assert_eq!(imp.group_name, orig.group_name);
        }

        // Verify double-encoded entities are decoded only once.
        let tricky = r#"<DL><p><DT><A HREF="https://example.com/?q=&amp;lt;">&amp;lt;tag&amp;gt;</A></DL>"#;
        let parsed_tricky = parse_netscape_bookmarks_html(tricky);
        assert_eq!(parsed_tricky[0].url, "https://example.com/?q=&lt;");
        assert_eq!(parsed_tricky[0].title, "&lt;tag&gt;");

        // Verify 20,000 item cap.
        let mut big_html = String::from("<DL><p>\n");
        for i in 0..20_050 {
            big_html.push_str(&format!(
                "<DT><A HREF=\"https://s{i}.example/\">Site {i}</A>\n"
            ));
        }
        big_html.push_str("</DL>");
        assert_eq!(
            parse_netscape_bookmarks_html(&big_html).len(),
            MAX_IMPORTED_BOOKMARKS
        );
    }

    #[test]
    fn malformed_stray_slash_and_unclosed_anchor_do_not_hang_or_swallow_items() {
        let html = r#"<DL><p>
            <DT><A / HREF="https://first.example/">First Unclosed
            <DT><A = HREF="https://second.example/">Second</A>
            <DT><H3>Klasör
            <DL><p>
                <DT><A HREF="https://third.example/">Third
            </DL>
        </DL>"#;
        let parsed = parse_netscape_bookmarks_html(html);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].url, "https://first.example/");
        assert_eq!(parsed[0].title, "First Unclosed");
        assert_eq!(parsed[1].url, "https://second.example/");
        assert_eq!(parsed[1].title, "Second");
        assert_eq!(parsed[2].url, "https://third.example/");
        assert_eq!(parsed[2].title, "Third");
        assert_eq!(parsed[2].group_name, "Klasör");
    }

    #[test]
    fn detect_all_chrome_profiles_in_optional_roots_handles_local_roaming_and_empty() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "anvil_chrome_opt_roots_{}_{nanos}",
            std::process::id()
        ));
        let local = root.join("Local");
        let roaming = root.join("Roaming");
        let chrome_def = local.join("Google").join("Chrome").join("User Data").join("Default");
        let opera_root = roaming.join("Opera Software").join("Opera Stable");
        std::fs::create_dir_all(&chrome_def).unwrap();
        std::fs::create_dir_all(&opera_root).unwrap();
        std::fs::write(chrome_def.join("Bookmarks"), "{}").unwrap();
        std::fs::write(opera_root.join("Bookmarks"), "{}").unwrap();

        assert!(detect_all_chrome_profiles_in_optional_roots(None, None).is_empty());

        let only_roaming = detect_all_chrome_profiles_in_optional_roots(None, Some(&roaming));
        assert_eq!(only_roaming.len(), 1);
        assert_eq!(only_roaming[0].browser_name, "Opera");

        let only_local = detect_all_chrome_profiles_in_optional_roots(Some(&local), None);
        assert_eq!(only_local.len(), 1);
        assert_eq!(only_local[0].browser_name, "Chrome");

        let both = detect_all_chrome_profiles_in_optional_roots(Some(&local), Some(&roaming));
        assert_eq!(both.len(), 2);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn detect_chrome_profile_prefers_chrome_over_edge_and_reads_local_state_name() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "anvil_chrome_profile_detect_{}_{nanos}",
            std::process::id()
        ));
        let chrome_ud = root.join("Google").join("Chrome").join("User Data");
        let chrome_def = chrome_ud.join("Default");
        let chrome_p2 = chrome_ud.join("Profile 2");
        let edge_ud = root.join("Microsoft").join("Edge").join("User Data");
        let edge_def = edge_ud.join("Default");
        std::fs::create_dir_all(&chrome_def).unwrap();
        std::fs::create_dir_all(&chrome_p2).unwrap();
        std::fs::create_dir_all(&edge_def).unwrap();

        std::fs::write(
            chrome_ud.join("Local State"),
            r#"{"profile":{"info_cache":{"Default":{"name":"Kişisel"},"Profile 2":{"name":"İş Profili"}}}}"#,
        )
        .unwrap();
        std::fs::write(chrome_def.join("Preferences"), "{}").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(chrome_p2.join("Login Data"), "SQLite format 3\0").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        // Edge is newer, yet Chrome MUST win whenever a valid Chrome profile exists.
        std::fs::write(edge_def.join("Preferences"), "{}").unwrap();

        let detected = detect_chrome_profile_in_base(&root).expect("should detect Chrome");
        assert_eq!(detected.browser_name, "Chrome");
        assert_eq!(detected.profile_dir, chrome_p2);
        assert_eq!(detected.dir_name, "Profile 2");
        assert_eq!(detected.profile_name, "İş Profili");
        assert!(detected.has_passwords);
        assert!(!detected.has_bookmarks);

        // Removing Chrome falls back cleanly to Edge.
        std::fs::remove_dir_all(&chrome_ud).unwrap();
        let edge_detected = detect_chrome_profile_in_base(&root).expect("should fall back to Edge");
        assert_eq!(edge_detected.browser_name, "Edge");
        assert_eq!(edge_detected.profile_dir, edge_def);
        assert_eq!(edge_detected.profile_name, "Default");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn detect_all_chrome_profiles_prefers_rich_profile_with_bookmarks_over_newer_empty_profile() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "anvil_chrome_rich_score_{}_{nanos}",
            std::process::id()
        ));
        let chrome_ud = root.join("Google").join("Chrome").join("User Data");
        let rich = chrome_ud.join("Default");
        let empty_newer = chrome_ud.join("Profile 1");
        std::fs::create_dir_all(&rich).unwrap();
        std::fs::create_dir_all(&empty_newer).unwrap();
        std::fs::write(
            chrome_ud.join("Local State"),
            r#"{"profile":{"info_cache":{"Default":{"name":"Mert"},"Profile 1":{"name":"Boş Profil"}}}}"#,
        )
        .unwrap();

        std::fs::write(rich.join("Bookmarks"), r#"{"roots":{}}"#).unwrap();
        std::fs::write(rich.join("Login Data For Account"), "SQLite format 3\0").unwrap();
        std::fs::write(rich.join("Preferences"), "{}").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        // Secondary profile has a newer Preferences file, yet NO bookmarks or passwords.
        std::fs::write(empty_newer.join("Preferences"), "{}").unwrap();

        let profiles = detect_all_chrome_profiles_in_base(&root);
        assert_eq!(profiles.len(), 2);
        assert_eq!(profiles[0].id, "Chrome|Default");
        assert_eq!(profiles[0].profile_name, "Mert");
        assert!(profiles[0].has_bookmarks);
        assert!(profiles[0].has_passwords);
        assert!(profiles[0].has_preferences);
        assert_eq!(profiles[1].id, "Chrome|Profile 1");
        assert!(!profiles[1].has_bookmarks);
        assert!(!profiles[1].has_passwords);

        let label = profiles[0].display_label();
        assert!(label.contains("Chrome — Mert (Default)"));
        assert!(label.contains("Yer İmleri"));
        assert!(label.contains("Şifreler"));

        assert_eq!(
            detect_chrome_profile_in_base(&root).unwrap().id,
            "Chrome|Default"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parse_chrome_bookmarks_json_reads_account_bookmark_roots_and_dedups() {
        let json = r#"{
            "roots": {
                "bookmark_bar": {
                    "type": "folder",
                    "name": "Bookmarks bar",
                    "children": [
                        { "type": "url", "name": "Shared", "url": "https://shared.example/" }
                    ]
                },
                "account_bookmark_bar": {
                    "type": "folder",
                    "name": "Bookmarks bar",
                    "children": [
                        { "type": "url", "name": "Shared Dup", "url": "https://shared.example/" },
                        { "type": "url", "name": "Account Bar Site", "url": "https://account-bar.example/" },
                        {
                            "type": "folder",
                            "name": "İşler",
                            "children": [
                                { "type": "url", "name": "Panel", "url": "https://panel.example/" }
                            ]
                        }
                    ]
                },
                "account_other": {
                    "type": "folder",
                    "name": "Other bookmarks",
                    "children": [
                        { "type": "url", "name": "Account Other", "url": "https://account-other.example/" }
                    ]
                },
                "account_synced": {
                    "type": "folder",
                    "name": "Mobile bookmarks",
                    "children": [
                        { "type": "url", "name": "Account Synced", "url": "https://account-synced.example/" }
                    ]
                },
                "custom_root": {
                    "type": "folder",
                    "name": "Extra Root",
                    "children": [
                        { "type": "url", "name": "Custom", "url": "https://custom.example/" }
                    ]
                },
                "sync_metadata": "ignored-string-value"
            }
        }"#;

        let items = parse_chrome_bookmarks_json(json).expect("JSON with account roots should parse");
        assert_eq!(items.len(), 6);
        assert_eq!(items[0].url, "https://shared.example/");
        assert_eq!(items[0].title, "Shared");
        assert_eq!(items[1].url, "https://account-bar.example/");
        assert_eq!(items[1].group_name, "Genel");
        assert_eq!(items[2].url, "https://panel.example/");
        assert_eq!(items[2].group_name, "İşler");
        assert_eq!(items[3].url, "https://account-other.example/");
        assert_eq!(items[4].url, "https://account-synced.example/");
        assert_eq!(items[5].url, "https://custom.example/");
    }

    #[cfg(windows)]
    #[test]
    fn import_all_reads_login_data_for_account_and_wal_and_bookmarks_bak() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "anvil_chrome_wal_bak_{}_{nanos}",
            std::process::id()
        ));
        let chrome_ud = root.join("Google").join("Chrome").join("User Data");
        let prof_dir = chrome_ud.join("Default");
        std::fs::create_dir_all(&prof_dir).unwrap();
        std::fs::write(
            chrome_ud.join("Local State"),
            r#"{"profile":{"info_cache":{"Default":{"name":"Mert"}}}}"#,
        )
        .unwrap();
        std::fs::write(prof_dir.join("Preferences"), "{}").unwrap();
        // No `Bookmarks` file; fall back to `Bookmarks.bak` + merge `Account Bookmarks`.
        std::fs::write(
            prof_dir.join("Bookmarks.bak"),
            r#"{"roots":{"account_bookmark_bar":{"type":"folder","name":"Bar","children":[{"type":"url","name":"Bak Site","url":"https://bak.example/"}]}}}"#,
        )
        .unwrap();
        std::fs::write(
            prof_dir.join("Account Bookmarks"),
            r#"{"roots":{"bookmark_bar":{"type":"folder","name":"Bar","children":[{"type":"url","name":"Acct Site","url":"https://acct.example/"},{"type":"url","name":"Bak Dup","url":"https://bak.example/"}]}}}"#,
        )
        .unwrap();

        let v20_blob = b"v20\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c\x0d\x0e\x0f\x10\x11\x12\x13\x14\x15\x16\x17\x18\x19\x1a\x1b\x1c".to_vec();
        // Keep a live WAL-mode writer connection open so recent rows live in `-wal`!
        let account_db_path = prof_dir.join("Login Data For Account");
        let wal_conn = Connection::open(&account_db_path).unwrap();
        wal_conn
            .execute_batch(
                "PRAGMA journal_mode=WAL;
                 PRAGMA wal_autocheckpoint=0;
                 CREATE TABLE logins (
                     origin_url TEXT NOT NULL,
                     action_url TEXT NOT NULL,
                     username_value TEXT,
                     password_value BLOB,
                     signon_realm TEXT NOT NULL,
                     blacklisted_by_user INTEGER NOT NULL DEFAULT 0
                 );",
            )
            .unwrap();
        wal_conn
            .execute(
                "INSERT INTO logins (origin_url, action_url, username_value, password_value, signon_realm, blacklisted_by_user)
                 VALUES (?1, '', ?2, ?3, ?1, 0)",
                rusqlite::params!["https://wal.example/login", "mert@example.com", v20_blob],
            )
            .unwrap();
        // Also insert a malformed v10 row (no Local State key) so failed_count > 0 is reported.
        let bad_v10 = b"v10\x00\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b".to_vec();
        wal_conn
            .execute(
                "INSERT INTO logins (origin_url, action_url, username_value, password_value, signon_realm, blacklisted_by_user)
                 VALUES (?1, '', ?2, ?3, ?1, 0)",
                rusqlite::params!["https://fail.example/login", "user@example.com", bad_v10],
            )
            .unwrap();

        let wal_sidecar = sqlite_sidecar_path(&account_db_path, "-wal");
        assert!(wal_sidecar.is_file(), "expected live -wal sidecar file");

        let bundle = import_from_chrome_selection_in_base(&root, Some("Chrome|Default"))
            .expect("should import Chrome|Default");
        assert_eq!(bundle.browser_name, "Chrome");
        assert_eq!(bundle.profile_name, "Mert (Default)");
        assert_eq!(bundle.bookmarks.len(), 2);
        assert_eq!(bundle.bookmarks[0].url, "https://bak.example/");
        assert_eq!(bundle.bookmarks[1].url, "https://acct.example/");
        assert_eq!(bundle.passwords.v20_protected_count, 1);
        assert_eq!(bundle.passwords.failed_count, 1);
        assert!(bundle
            .warnings
            .iter()
            .any(|w| w.contains("App-Bound (v20)") && w.contains("Şifre CSV'si İçe Aktar")));
        assert!(bundle
            .warnings
            .iter()
            .any(|w| w.contains("1 şifre kaydı çözülemedi")));
        assert!(!bundle
            .warnings
            .iter()
            .any(|w| w.contains("Bookmarks dosyası bulunamadı")));

        // Path traversal / unknown ID must be rejected.
        assert!(import_from_chrome_selection_in_base(&root, Some("Chrome|../../etc")).is_err());

        drop(wal_conn);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn import_all_profiles_merges_bookmarks_and_passwords_across_profiles() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "anvil_chrome_merge_all_{}_{nanos}",
            std::process::id()
        ));
        let chrome_ud = root.join("Google").join("Chrome").join("User Data");
        let p_def = chrome_ud.join("Default");
        let p_one = chrome_ud.join("Profile 1");
        std::fs::create_dir_all(&p_def).unwrap();
        std::fs::create_dir_all(&p_one).unwrap();
        std::fs::write(
            chrome_ud.join("Local State"),
            r#"{"profile":{"info_cache":{"Default":{"name":"Kişisel"},"Profile 1":{"name":"İş"}}}}"#,
        )
        .unwrap();

        std::fs::write(
            p_def.join("Preferences"),
            r#"{"homepage":"https://home.example/","homepage_is_newtabpage":false}"#,
        )
        .unwrap();
        std::fs::write(
            p_def.join("Bookmarks"),
            r#"{"roots":{"bookmark_bar":{"type":"folder","name":"Bar","children":[{"type":"url","name":"One","url":"https://one.example/"},{"type":"url","name":"Shared","url":"https://shared.example/"}]}}}"#,
        )
        .unwrap();
        std::fs::write(
            p_one.join("Bookmarks"),
            r#"{"roots":{"account_bookmark_bar":{"type":"folder","name":"Bar","children":[{"type":"url","name":"Shared Dup","url":"https://shared.example/"},{"type":"url","name":"Two","url":"https://two.example/"}]}}}"#,
        )
        .unwrap();

        let v20_blob = b"v20\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c\x0d\x0e\x0f\x10\x11\x12\x13\x14\x15\x16\x17\x18\x19\x1a\x1b\x1c".to_vec();
        for (dir, host) in [(&p_def, "https://a.example/"), (&p_one, "https://b.example/")] {
            let db = dir.join("Login Data");
            let conn = Connection::open(&db).unwrap();
            conn.execute_batch(
                "CREATE TABLE logins (
                    origin_url TEXT NOT NULL,
                    action_url TEXT NOT NULL,
                    username_value TEXT,
                    password_value BLOB,
                    signon_realm TEXT NOT NULL,
                    blacklisted_by_user INTEGER NOT NULL DEFAULT 0
                );",
            )
            .unwrap();
            conn.execute(
                "INSERT INTO logins (origin_url, action_url, username_value, password_value, signon_realm, blacklisted_by_user)
                 VALUES (?1, '', 'u', ?2, ?1, 0)",
                rusqlite::params![host, v20_blob],
            )
            .unwrap();
        }

        let bundle = import_from_chrome_selection_in_base(&root, Some(ALL_PROFILES_ID))
            .expect("should merge all Chrome profiles");
        assert_eq!(bundle.browser_name, "Chrome");
        assert_eq!(bundle.profile_name, "Tüm Profiller (2 profil)");
        assert_eq!(
            bundle
                .settings
                .as_ref()
                .and_then(|s| s.homepage_url.as_deref()),
            Some("https://home.example/")
        );
        assert_eq!(bundle.bookmarks.len(), 3);
        assert_eq!(bundle.bookmarks[0].url, "https://one.example/");
        assert_eq!(bundle.bookmarks[1].url, "https://shared.example/");
        assert_eq!(bundle.bookmarks[2].url, "https://two.example/");
        assert_eq!(bundle.passwords.v20_protected_count, 2);
        assert_eq!(
            bundle
                .warnings
                .iter()
                .filter(|w| w.contains("App-Bound (v20)"))
                .count(),
            1
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parse_chrome_preferences_json_extracts_all_supported_settings_zooms_and_permissions() {
        let dl_dir = std::env::temp_dir();
        let dl_dir_json = serde_json::to_string(&dl_dir.to_string_lossy().to_string()).unwrap();
        let json = format!(
            r#"{{
                "session": {{ "restore_on_startup": 4 }},
                "homepage": "https://example.org/start",
                "homepage_is_newtabpage": false,
                "browser": {{ "show_home_button": true }},
                "default_search_provider_data": {{
                    "template_url_data": {{
                        "short_name": "Yandex",
                        "url": "https://yandex.com.tr/search/?text={{searchTerms}}"
                    }}
                }},
                "download": {{ "default_directory": {dl_dir_json} }},
                "credentials_enable_service": false,
                "autofill": {{ "profile_enabled": true }},
                "partition": {{
                    "default_zoom_level": {{ "x": 1.0 }},
                    "per_host_zoom_levels": {{
                        "0": {{
                            "www.example.com": {{ "zoom_level": 2.0 }},
                            "localhost:3000": -1.0,
                            "bad host": {{ "zoom_level": 1.0 }}
                        }}
                    }}
                }},
                "profile": {{
                    "content_settings": {{
                        "exceptions": {{
                            "media_stream_camera": {{
                                "https://meet.google.com:443,*": {{ "setting": 1 }}
                            }},
                            "media_stream_mic": {{
                                "https://zoom.us:443,*": {{ "setting": 2 }}
                            }},
                            "geolocation": {{
                                "https://maps.example,*": {{ "setting": 1 }}
                            }},
                            "notifications": {{
                                "https://news.example,*": {{ "setting": 2 }},
                                "https://*.wildcard.example,*": {{ "setting": 1 }}
                            }},
                            "clipboard": {{
                                "https://docs.example,*": {{ "setting": 1 }}
                            }}
                        }}
                    }}
                }}
            }}"#
        );

        let parsed = parse_chrome_preferences_json(&json).expect("preferences should parse");
        assert_eq!(parsed.startup_behavior, Some(StartupBehavior::OpenHomepage));
        assert_eq!(parsed.homepage_url.as_deref(), Some("https://example.org/start"));
        assert_eq!(parsed.show_home_button, Some(true));
        assert_eq!(parsed.search_engine, None);
        assert_eq!(
            parsed.custom_search_url.as_deref(),
            Some("https://yandex.com.tr/search/?text={query}")
        );
        assert_eq!(parsed.download_dir.as_deref(), Some(dl_dir.to_string_lossy().as_ref()));
        assert_eq!(parsed.password_autosave_enabled, Some(false));
        assert_eq!(parsed.general_autofill_enabled, Some(true));
        assert_eq!(parsed.default_zoom_percent, Some(120));
        assert_eq!(parsed.site_zooms.len(), 2);
        let ex_zoom = parsed
            .site_zooms
            .iter()
            .find(|(h, _)| h == "example.com")
            .unwrap()
            .1;
        assert!((ex_zoom - 1.44).abs() < 0.001);
        assert_eq!(parsed.site_permissions.len(), 5);
        assert!(parsed.site_permissions.contains(&(
            "https://meet.google.com".to_string(),
            "camera".to_string(),
            true
        )));
        assert!(parsed.site_permissions.contains(&(
            "https://zoom.us".to_string(),
            "microphone".to_string(),
            false
        )));
        assert!(parsed.site_permissions.contains(&(
            "https://docs.example".to_string(),
            "clipboard_read".to_string(),
            true
        )));

        let mut settings = Settings::default();
        let applied = apply_imported_chrome_settings(&mut settings, &parsed);
        assert_eq!(applied, 13);
        assert_eq!(settings.startup_behavior, StartupBehavior::OpenHomepage);
        assert_eq!(settings.homepage_url, "https://example.org/start");
        assert!(settings.show_home_button);
        assert_eq!(settings.default_zoom_percent, 120);
        assert!(!settings.password_autosave_enabled);
        assert!(settings.general_autofill_enabled);
        assert!(
            settings.site_permissions["https://meet.google.com"]["camera"]
        );

        // Built-in engine recognition + Local State DPAPI prefix check.
        let ddg_json = r#"{"default_search_provider_data":{"template_url_data":{"short_name":"DuckDuckGo","url":"https://duckduckgo.com/?q={searchTerms}"}}}"#;
        assert_eq!(
            parse_chrome_preferences_json(ddg_json).unwrap().search_engine,
            Some(SearchEngine::DuckDuckGo)
        );
        // Base64("DPAPIsecret") == "RFBBUElzZWNyZXQ="
        let ls = r#"{"os_crypt":{"encrypted_key":"RFBBUElzZWNyZXQ="}}"#;
        assert_eq!(parse_chrome_local_state_dpapi_blob(ls).unwrap(), b"secret");
        assert!(parse_chrome_local_state_dpapi_blob(r#"{"os_crypt":{"encrypted_key":"c2VjcmV0"}}"#).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn aes_256_gcm_cng_decrypt_matches_nist_vector_and_rejects_tampered_tag() {
        // NIST SP 800-38D Appendix B, Test Case 14 (256-bit key, 96-bit IV, 128-bit PT, empty AAD)
        let key = [0u8; 32];
        let iv = [0u8; 12];
        let expected_pt = [0u8; 16];
        let ct = [
            0xce, 0xa7, 0x40, 0x3d, 0x4d, 0x60, 0x6b, 0x6e,
            0x07, 0x4e, 0xc5, 0xd3, 0xba, 0xf3, 0x9d, 0x18,
        ];
        let tag = [
            0xd0, 0xd1, 0xc8, 0xa7, 0x99, 0x99, 0x6b, 0xf0,
            0x26, 0x5b, 0x98, 0xb5, 0xd4, 0x8a, 0xb9, 0x19,
        ];

        let pt = win_crypto::aes_256_gcm_decrypt_cng(&key, &iv, &ct, &tag)
            .expect("NIST AES-256-GCM vector should decrypt cleanly");
        assert_eq!(pt.as_slice(), &expected_pt);

        // Tampered tag must fail authentication.
        let mut bad_tag = tag;
        bad_tag[0] ^= 0x01;
        assert!(win_crypto::aes_256_gcm_decrypt_cng(&key, &iv, &ct, &bad_tag).is_err());

        // Tampered ciphertext must fail authentication.
        let mut bad_ct = ct;
        bad_ct[5] ^= 0x80;
        assert!(win_crypto::aes_256_gcm_decrypt_cng(&key, &iv, &bad_ct, &tag).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn read_chrome_login_data_handles_v10_and_counts_v20_without_bypass() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let db_path = std::env::temp_dir().join(format!(
            "anvil_login_data_test_{}_{nanos}.sqlite",
            std::process::id()
        ));
        let _guard = TempFileGuard(db_path.clone());

        let key = [0x42u8; 32];
        let nonce = [0x11u8; 12];
        let (ct, tag) = win_crypto::aes_256_gcm_encrypt_cng(&key, &nonce, b"super-secret-pw")
            .expect("encrypt synthetic v10 row");
        let mut v10_blob = Vec::with_capacity(3 + 12 + ct.len() + 16);
        v10_blob.extend_from_slice(b"v10");
        v10_blob.extend_from_slice(&nonce);
        v10_blob.extend_from_slice(&ct);
        v10_blob.extend_from_slice(&tag);

        let v20_blob = b"v20\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c\x0d\x0e\x0f\x10\x11\x12\x13\x14\x15\x16\x17\x18\x19\x1a\x1b\x1c".to_vec();

        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE logins (
                    origin_url TEXT NOT NULL,
                    action_url TEXT NOT NULL,
                    username_value TEXT,
                    password_value BLOB,
                    signon_realm TEXT NOT NULL,
                    blacklisted_by_user INTEGER NOT NULL DEFAULT 0
                );",
            )
            .unwrap();
            conn.execute(
                "INSERT INTO logins (origin_url, action_url, username_value, password_value, signon_realm, blacklisted_by_user)
                 VALUES (?1, '', ?2, ?3, ?1, 0)",
                rusqlite::params!["https://www.github.com/login", "dev@example.com", v10_blob],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO logins (origin_url, action_url, username_value, password_value, signon_realm, blacklisted_by_user)
                 VALUES (?1, '', ?2, ?3, ?1, 0)",
                rusqlite::params!["https://accounts.example.com/", "v20user", v20_blob],
            )
            .unwrap();
        }

        let outcome = read_chrome_login_data_sqlite(&db_path, Some(&key))
            .expect("should read Login Data");
        assert_eq!(outcome.v20_protected_count, 1);
        assert_eq!(outcome.failed_count, 0);
        assert_eq!(outcome.credentials.len(), 1);
        assert_eq!(outcome.credentials[0].host, "github.com");
        assert_eq!(outcome.credentials[0].username, "dev@example.com");
        assert_eq!(outcome.credentials[0].password, "super-secret-pw");
        assert!(outcome
            .warning
            .as_deref()
            .is_some_and(|w| w.contains("v20") && w.contains("CSV İçe Aktar")));
    }

    #[test]
    fn detect_all_profiles_discovers_brave_opera_custom_profile_names_and_parses_auto_json_or_html() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "anvil_chromium_all_{}_{nanos}",
            std::process::id()
        ));
        let local = root.join("Local");
        let roaming = root.join("Roaming");

        // Brave custom profile name ("WorkProfile") with Account Bookmarks.bak only.
        let brave_ud = local
            .join("BraveSoftware")
            .join("Brave-Browser")
            .join("User Data");
        let brave_work = brave_ud.join("WorkProfile");
        let brave_cache = brave_ud.join("GrShaderCache");
        let brave_guest = brave_ud.join("Guest Profile");
        std::fs::create_dir_all(&brave_work).unwrap();
        std::fs::create_dir_all(&brave_cache).unwrap();
        std::fs::create_dir_all(&brave_guest).unwrap();
        std::fs::write(
            brave_ud.join("Local State"),
            r#"{"profile":{"info_cache":{"WorkProfile":{"name":"İş Brave"}}}}"#,
        )
        .unwrap();
        std::fs::write(
            brave_work.join("Account Bookmarks.bak"),
            r#"{"roots":{"account_bookmark_bar":{"type":"folder","name":"Bar","children":[{"type":"url","name":"Brave Site","url":"https://brave.example/"}]}}}"#,
        )
        .unwrap();
        // System/cache folders must be ignored even if they contain a marker file.
        std::fs::write(brave_cache.join("Preferences"), "{}").unwrap();
        std::fs::write(brave_guest.join("Preferences"), "{}").unwrap();

        // Opera GX under ROAMING APPDATA with Bookmarks directly inside Opera GX Stable (legacy layout).
        let opera_gx = roaming.join("Opera Software").join("Opera GX Stable");
        std::fs::create_dir_all(&opera_gx).unwrap();
        std::fs::write(opera_gx.join("Preferences"), "{}").unwrap();
        std::fs::write(
            opera_gx.join("Bookmarks"),
            r#"{"roots":{"bookmark_bar":{"type":"folder","name":"Bar","children":[{"type":"url","name":"GX Site","url":"https://gx.example/"}]}}}"#,
        )
        .unwrap();

        // Modern Opera Stable under ROAMING APPDATA with Default\Bookmarks + root Local State,
        // plus a dot-dir and Cache dir that must be ignored.
        let opera_stable = roaming.join("Opera Software").join("Opera Stable");
        let opera_default = opera_stable.join("Default");
        let opera_dot = opera_stable.join(".hidden");
        let opera_cache = opera_stable.join("Cache");
        std::fs::create_dir_all(&opera_default).unwrap();
        std::fs::create_dir_all(&opera_dot).unwrap();
        std::fs::create_dir_all(&opera_cache).unwrap();
        std::fs::write(
            opera_stable.join("Local State"),
            r#"{"profile":{"info_cache":{"Default":{"name":"Opera Ana"}}}}"#,
        )
        .unwrap();
        std::fs::write(
            opera_default.join("Bookmarks"),
            r#"{"roots":{"bookmark_bar":{"type":"folder","name":"Bar","children":[{"type":"url","name":"Opera One","url":"https://opera.example/"}]}}}"#,
        )
        .unwrap();
        std::fs::write(opera_dot.join("Preferences"), "{}").unwrap();
        std::fs::write(opera_cache.join("Preferences"), "{}").unwrap();

        let profiles = detect_all_chrome_profiles_in_roots(&local, Some(&roaming));
        assert_eq!(profiles.len(), 3);
        let brave = profiles
            .iter()
            .find(|p| p.browser_name == "Brave")
            .expect("should detect Brave custom profile");
        assert_eq!(brave.dir_name, "WorkProfile");
        assert_eq!(brave.profile_name, "İş Brave");
        assert!(brave.has_bookmarks);

        let (brave_bms, brave_found, _) = import_bookmarks_from_profile(brave);
        assert!(brave_found);
        assert_eq!(brave_bms.len(), 1);
        assert_eq!(brave_bms[0].url, "https://brave.example/");

        let gx = profiles
            .iter()
            .find(|p| p.browser_name == "Opera GX")
            .expect("should detect Opera GX roaming profile");
        assert_eq!(gx.user_data_dir, gx.profile_dir);
        assert_eq!(gx.dir_name, "Opera GX Stable");
        assert!(gx.has_bookmarks);

        let (gx_bms, gx_found, _) = import_bookmarks_from_profile(gx);
        assert!(gx_found);
        assert_eq!(gx_bms.len(), 1);
        assert_eq!(gx_bms[0].url, "https://gx.example/");

        let opera = profiles
            .iter()
            .find(|p| p.browser_name == "Opera")
            .expect("should detect modern Opera Stable\\Default profile");
        assert_eq!(opera.user_data_dir, opera_stable);
        assert_eq!(opera.profile_dir, opera_default);
        assert_eq!(opera.dir_name, "Default");
        assert_eq!(opera.profile_name, "Opera Ana");
        assert!(opera.has_bookmarks);

        let (opera_bms, opera_found, _) = import_bookmarks_from_profile(opera);
        assert!(opera_found);
        assert_eq!(opera_bms.len(), 1);
        assert_eq!(opera_bms[0].url, "https://opera.example/");

        // Auto parser handles BOM + leading whitespace (in either order) for JSON and Netscape HTML,
        // and explicitly rejects unsupported JSON arrays.
        let json_auto = "  \u{feff} \n{\"roots\":{\"bookmark_bar\":{\"type\":\"folder\",\"name\":\"Bar\",\"children\":[{\"type\":\"url\",\"name\":\"Auto JSON\",\"url\":\"https://json.example/\"}]}}}";
        let from_json = parse_bookmarks_auto(json_auto).expect("auto JSON should parse");
        assert_eq!(from_json.len(), 1);
        assert_eq!(from_json[0].url, "https://json.example/");

        let html_auto = " \u{feff}\n<!DOCTYPE NETSCAPE-Bookmark-file-1><DL><p><DT><A HREF=\"https://html.example/\">Auto HTML</A></DL>";
        let from_html = parse_bookmarks_auto(html_auto).expect("auto HTML should parse");
        assert_eq!(from_html.len(), 1);
        assert_eq!(from_html[0].url, "https://html.example/");

        assert!(parse_bookmarks_auto("   {broken json").is_err());
        assert!(parse_bookmarks_auto(" \u{feff}[{\"url\":\"https://example.com\"}]").is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn wave2_nested_folders_canonical_dedup_wal_fallback_and_firefox_bookmarks() {
        // 1. Nested folder hierarchy in Chrome JSON + URL canonicalization & dedup.
        let json = r#"{
            "roots": {
                "bookmark_bar": {
                    "type": "folder",
                    "name": "Yer İmleri Çubuğu",
                    "children": [
                        {
                            "type": "folder",
                            "name": "Work",
                            "children": [
                                {
                                    "type": "folder",
                                    "name": "Docs",
                                    "children": [
                                        {"type": "url", "name": "Work Spec", "url": "https://work.example"},
                                        {"type": "url", "name": "Work Spec Dup", "url": "https://work.example/"}
                                    ]
                                }
                            ]
                        },
                        {
                            "type": "folder",
                            "name": "Personal",
                            "children": [
                                {
                                    "type": "folder",
                                    "name": "Docs",
                                    "children": [
                                        {"type": "url", "name": "Personal Note", "url": "https://personal.example"}
                                    ]
                                }
                            ]
                        }
                    ]
                }
            }
        }"#;
        let json_bms = parse_chrome_bookmarks_json(json).unwrap();
        assert_eq!(json_bms.len(), 2);
        assert_eq!(json_bms[0].url, "https://work.example/");
        assert_eq!(json_bms[0].group_name, "Work / Docs");
        assert_eq!(json_bms[1].url, "https://personal.example/");
        assert_eq!(json_bms[1].group_name, "Personal / Docs");

        // 2. Nested folder hierarchy & dedup in Netscape HTML.
        let html = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
        <DL><p>
            <DT><H3>Bookmarks Bar</H3>
            <DL><p>
                <DT><H3>Work</H3>
                <DL><p>
                    <DT><H3>Docs</H3>
                    <DL><p>
                        <DT><A HREF="https://a.example">A1</A>
                        <DT><A HREF="https://a.example/">A2 Dup</A>
                    </DL><p>
                </DL><p>
            </DL><p>
        </DL><p>"#;
        let html_bms = parse_netscape_bookmarks_html(html);
        assert_eq!(html_bms.len(), 1);
        assert_eq!(html_bms[0].url, "https://a.example/");
        assert_eq!(html_bms[0].group_name, "Work / Docs");

        // 3. Long nested folder path is bounded to <= 64 chars.
        let long_group = format_folder_hierarchy(&[
            "VeryLongTopLevelFolderName".to_string(),
            "AnotherVeryLongSubFolderName".to_string(),
            "DeepLeafFolderName".to_string(),
        ]);
        assert!(long_group.chars().count() <= MAX_FOLDER_GROUP_CHARS);

        // 4. Firefox profile discovery + places.sqlite bookmark import.
        let root = std::env::temp_dir().join(format!(
            "anvil_wave2_firefox_test_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let local = root.join("Local");
        let roaming = root.join("Roaming");
        let ff_prof = roaming
            .join("Mozilla")
            .join("Firefox")
            .join("Profiles")
            .join("abc12345.default-release");
        std::fs::create_dir_all(&local).unwrap();
        std::fs::create_dir_all(&ff_prof).unwrap();
        let places = ff_prof.join("places.sqlite");
        {
            let conn = Connection::open(&places).unwrap();
            conn.execute_batch(
                "CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url TEXT, title TEXT);
                 CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, parent INTEGER, title TEXT, dateAdded INTEGER);
                 INSERT INTO moz_bookmarks VALUES (1, 2, NULL, 0, 'root', 1);
                 INSERT INTO moz_bookmarks VALUES (2, 2, NULL, 1, 'toolbar', 2);
                 INSERT INTO moz_bookmarks VALUES (10, 2, NULL, 2, 'Dev', 3);
                 INSERT INTO moz_bookmarks VALUES (11, 2, NULL, 10, 'Rust', 4);
                 INSERT INTO moz_places VALUES (100, 'https://rust-lang.org', 'Rust Lang');
                 INSERT INTO moz_bookmarks VALUES (20, 1, 100, 11, 'Rust Home', 5);
                 INSERT INTO moz_places VALUES (101, 'place:type=6', 'Smart Folder');
                 INSERT INTO moz_bookmarks VALUES (21, 1, 101, 2, 'Smart', 6);",
            )
            .unwrap();
        }
        let detected = detect_all_chrome_profiles_in_roots(&local, Some(&roaming));
        let ff = detected
            .iter()
            .find(|p| p.browser_name == "Firefox")
            .expect("Firefox profile should be discovered");
        assert_eq!(ff.profile_name, "default-release");
        assert!(ff.has_bookmarks);
        assert!(!ff.has_passwords);

        let (ff_bms, found, warnings) = import_bookmarks_from_profile(ff);
        assert!(found);
        assert!(warnings.is_empty());
        assert_eq!(ff_bms.len(), 1);
        assert_eq!(ff_bms[0].url, "https://rust-lang.org/");
        assert_eq!(ff_bms[0].title, "Rust Home");
        assert_eq!(ff_bms[0].group_name, "Dev / Rust");

        let auto = import_bookmarks_from_detected_profiles(&detected, Some(ALL_PROFILES_ID)).unwrap();
        assert_eq!(auto.bookmarks.len(), 1);
        assert!(auto.source_label.contains("Tüm Profiller"));

        // 5. Corrupt -wal sidecar falls back cleanly to base DB copy.
        let login_db = root.join("Login Data");
        {
            let conn = Connection::open(&login_db).unwrap();
            conn.execute_batch(
                "CREATE TABLE logins (origin_url TEXT, action_url TEXT, username_value TEXT, password_value BLOB, signon_realm TEXT, blacklisted_by_user INTEGER);
                 INSERT INTO logins VALUES ('https://site.example/login', '', 'u', X'76323031323334', 'https://site.example/', 0);",
            )
            .unwrap();
        }
        std::fs::write(sqlite_sidecar_path(&login_db, "-wal"), b"CORRUPT_WAL_BYTES_12345").unwrap();
        let outcome = read_login_db_via_shared_copy(&login_db, None).unwrap();
        assert_eq!(outcome.v20_protected_count, 1);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn firefox_only_merge_omits_bogus_bookmarks_warning_and_shared_copy_formats_label_and_mb() {
        let root = std::env::temp_dir().join(format!(
            "anvil_flaw15_firefox_test_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let local = root.join("Local");
        let roaming = root.join("Roaming");
        std::fs::create_dir_all(&local).unwrap();

        for (dir_name, url, title) in [
            ("aaa11111.default-release", "https://rust-lang.org/", "Rust"),
            ("bbb22222.work", "https://docs.rs/", "Docs.rs"),
        ] {
            let prof = roaming
                .join("Mozilla")
                .join("Firefox")
                .join("Profiles")
                .join(dir_name);
            std::fs::create_dir_all(&prof).unwrap();
            let places = prof.join("places.sqlite");
            let conn = Connection::open(&places).unwrap();
            conn.execute_batch(&format!(
                "CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url TEXT, title TEXT);
                 CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, parent INTEGER, title TEXT, dateAdded INTEGER);
                 INSERT INTO moz_bookmarks VALUES (1, 2, NULL, 0, 'root', 1);
                 INSERT INTO moz_bookmarks VALUES (2, 2, NULL, 1, 'toolbar', 2);
                 INSERT INTO moz_places VALUES (100, '{url}', '{title}');
                 INSERT INTO moz_bookmarks VALUES (20, 1, 100, 2, '{title}', 5);"
            ))
            .unwrap();
        }

        let bundle =
            import_from_chrome_selection_in_roots(Some(&local), Some(&roaming), Some(ALL_PROFILES_ID))
                .expect("Firefox-only merge should succeed");
        assert_eq!(bundle.bookmarks.len(), 2);
        assert!(
            !bundle
                .warnings
                .iter()
                .any(|w| w.contains("Bookmarks dosyası bulunamadı")),
            "Firefox-only import must not emit bogus missing Bookmarks warning: {:?}",
            bundle.warnings
        );

        #[cfg(windows)]
        {
            let oversized = root.join("oversized.sqlite");
            let dst = root.join("oversized_copy.sqlite");
            std::fs::write(&oversized, vec![0u8; 2 * 1024 * 1024 + 16]).unwrap();
            let err = win_crypto::copy_file_shared_read(
                &oversized,
                &dst,
                2 * 1024 * 1024,
                "Firefox places.sqlite",
            )
            .expect_err("oversized file should be rejected");
            assert!(err.contains("Firefox places.sqlite"), "got: {err}");
            assert!(err.contains("2 MB"), "got: {err}");
            assert!(!err.contains("Login Data"), "got: {err}");
            assert!(!err.contains("64 MB"), "got: {err}");

            let missing_err = win_crypto::copy_file_shared_read(
                &root.join("does_not_exist.sqlite"),
                &dst,
                512 * 1024 * 1024,
                "Firefox places.sqlite",
            )
            .expect_err("missing file should fail");
            assert!(missing_err.contains("Firefox places.sqlite"), "got: {missing_err}");
            assert!(!missing_err.contains("Login Data"), "got: {missing_err}");
        }

        let _ = std::fs::remove_dir_all(&root);
    }
}
