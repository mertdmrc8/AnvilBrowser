use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::theme::ThemeId;

pub const HOME_PAGE_URL: &str = "anvil://home";
pub const SETTINGS_PAGE_URL: &str = "anvil://settings";
pub const PASSWORDS_PAGE_URL: &str = "anvil://passwords";
pub const HISTORY_PAGE_URL: &str = "anvil://history";
pub const DOWNLOADS_PAGE_URL: &str = "anvil://downloads";
pub const CRASH_PAGE_URL: &str = "anvil://crash";

pub fn canonical_internal_url(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    let no_frag = trimmed.split('#').next().unwrap_or(trimmed);
    let no_slash = no_frag.strip_suffix('/').unwrap_or(no_frag);
    [
        HOME_PAGE_URL,
        SETTINGS_PAGE_URL,
        PASSWORDS_PAGE_URL,
        HISTORY_PAGE_URL,
        DOWNLOADS_PAGE_URL,
        CRASH_PAGE_URL,
    ]
    .into_iter()
    .find(|&route| no_slash.eq_ignore_ascii_case(route))
}

pub fn is_internal_url(url: &str) -> bool {
    canonical_internal_url(url).is_some()
}

fn default_homepage_url() -> String {
    HOME_PAGE_URL.to_string()
}

fn default_true() -> bool {
    true
}

fn default_zoom_percent() -> u16 {
    100
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TabBarPosition {
    #[default]
    Left,
    Top,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GpuAccelerationMode {
    /// Hardware GPU acceleration (bypassing overly strict driver blocklists) with automatic
    /// SwiftShader WebGL 2 fallback when hardware GPU is unavailable (e.g. VM/RDP/driver crash).
    #[default]
    Auto,
    /// Strict hardware GPU acceleration without SwiftShader software fallback.
    Hardware,
    /// Software rendering with SwiftShader WebGL 2 (useful for unstable or freezing GPU drivers).
    Software,
}

impl GpuAccelerationMode {
    pub const ALL: [GpuAccelerationMode; 3] = [
        GpuAccelerationMode::Auto,
        GpuAccelerationMode::Hardware,
        GpuAccelerationMode::Software,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Hardware => "hardware",
            Self::Software => "software",
        }
    }

    pub fn label_tr(self) -> &'static str {
        match self {
            Self::Auto => "Otomatik (Önerilen)",
            Self::Hardware => "Yalnızca Donanım GPU",
            Self::Software => "Yazılım (Uyumluluk)",
        }
    }

    /// Chromium / WebView2 `AdditionalBrowserArguments` for this graphics mode.
    ///
    /// Notes:
    /// - Preserves GPU sandboxing, desktop User-Agent, and Sec-CH-UA headers.
    /// - `--enable-unsafe-swiftshader` only activates as a fallback when hardware WebGL is
    ///   unavailable or fails (Chromium 137+ removed automatic SwiftShader fallback for WebGL 2).
    pub fn webview_browser_args(self) -> &'static str {
        match self {
            Self::Auto => "--ignore-gpu-blocklist --enable-webgl --enable-unsafe-swiftshader",
            Self::Hardware => "--ignore-gpu-blocklist --enable-webgl",
            Self::Software => "--disable-gpu --enable-unsafe-swiftshader",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AnimationSpeed {
    Off,
    Fast,
    #[default]
    Normal,
    Smooth,
    Cinematic,
}

impl AnimationSpeed {
    pub const ALL: [AnimationSpeed; 5] = [
        AnimationSpeed::Off,
        AnimationSpeed::Fast,
        AnimationSpeed::Normal,
        AnimationSpeed::Smooth,
        AnimationSpeed::Cinematic,
    ];

    pub fn duration_scale(self) -> f32 {
        match self {
            AnimationSpeed::Off => 0.0,
            AnimationSpeed::Fast => 0.6,
            AnimationSpeed::Normal => 1.0,
            AnimationSpeed::Smooth => 1.45,
            AnimationSpeed::Cinematic => 1.95,
        }
    }

    pub fn label_tr(self) -> &'static str {
        match self {
            AnimationSpeed::Off => "Kapalı",
            AnimationSpeed::Fast => "Hızlı",
            AnimationSpeed::Normal => "Normal",
            AnimationSpeed::Smooth => "Akıcı",
            AnimationSpeed::Cinematic => "Sinematik",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    root: PathBuf,
}

impl AppPaths {
    pub fn from_base(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn default_windows() -> Self {
        let root = std::env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(|base| PathBuf::from(base).join("AnvilBrowser"))
            .unwrap_or_else(|| {
                std::env::current_dir()
                    .unwrap_or_else(|_| PathBuf::from("."))
                    .join(".anvil-browser")
            });
        Self { root }
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        for dir in [
            self.root(),
            self.webview_profile_dir(),
            self.previews_dir(),
            self.favicons_dir(),
            self.filters_dir(),
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    pub fn root(&self) -> PathBuf {
        self.root.clone()
    }

    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    pub fn session_file(&self) -> PathBuf {
        self.root.join("session.json")
    }

    pub fn db_file(&self) -> PathBuf {
        self.root.join("browser.db")
    }

    pub fn webview_profile_dir(&self) -> PathBuf {
        self.root.join("Profiles").join("Default").join("WebView2")
    }

    pub fn previews_dir(&self) -> PathBuf {
        self.root.join("cache").join("previews")
    }

    pub fn favicons_dir(&self) -> PathBuf {
        self.root.join("cache").join("favicons")
    }

    pub fn filters_dir(&self) -> PathBuf {
        self.root.join("filters")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SearchEngine {
    #[default]
    Google,
    DuckDuckGo,
    Brave,
    Bing,
}

impl SearchEngine {
    pub fn name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Brave => "Brave",
            Self::Bing => "Bing",
        }
    }

    pub fn search_url(self, query: &str) -> String {
        let base = match self {
            Self::Google => "https://www.google.com/search",
            Self::DuckDuckGo => "https://duckduckgo.com/",
            Self::Brave => "https://search.brave.com/search",
            Self::Bing => "https://www.bing.com/search",
        };
        url::Url::parse_with_params(base, [("q", query)])
            .map(String::from)
            .unwrap_or_else(|_| base.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NewTabBehavior {
    #[default]
    AnvilHome,
    SameAsHomepage,
    Google,
    Blank,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StartupBehavior {
    #[default]
    RestoreSession,
    OpenHomepage,
    OpenNewTab,
}

fn deserialize_theme_with_legacy<'de, D>(deserializer: D) -> Result<ThemeId, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = serde_json::Value::deserialize(deserializer)?;
    Ok(match raw {
        serde_json::Value::String(s) => migrate_theme_id(&s),
        _ => ThemeId::default(),
    })
}

fn migrate_theme_id(raw: &str) -> ThemeId {
    match raw {
        "swiss-ink" => ThemeId::SwissInk,
        "swiss-nocturne" => ThemeId::SwissNocturne,
        "swiss-blueprint" => ThemeId::SwissBlueprint,
        "swiss-newsprint" => ThemeId::SwissNewsprint,
        "sunset-glass" => ThemeId::SunsetGlass,
        "dawn-apricot-glass" => ThemeId::DawnApricotGlass,
        "velvet-espresso-glass" => ThemeId::VelvetEspressoGlass,
        "dusk-split-glass" => ThemeId::DuskSplitGlass,
        // Legacy v0.1.0–v0.5.0 settings.json migration:
        "liquid-glass" | "aurora-glass" | "IndigoEmber" => ThemeId::SunsetGlass,
        "FrostedGlass" => ThemeId::DawnApricotGlass,
        "GraphiteAmber" => ThemeId::VelvetEspressoGlass,
        "OledCarbon" | "MidnightShield" | "StudioCanvas" => ThemeId::SwissNocturne,
        "NordicTeal" => ThemeId::SwissNewsprint,
        "SwissMono" => ThemeId::SwissInk,
        _ => ThemeId::default(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(default, deserialize_with = "deserialize_theme_with_legacy")]
    pub theme: ThemeId,
    pub search_engine: SearchEngine,
    pub auto_sleep_minutes: u32,
    pub workspace_grace_seconds: u32,
    pub sidebar_expanded: bool,
    pub adblock_enabled: bool,
    pub adblock_paused_domains: BTreeSet<String>,
    pub never_sleep_domains: BTreeSet<String>,
    #[serde(default = "default_homepage_url")]
    pub homepage_url: String,
    #[serde(default)]
    pub new_tab_behavior: NewTabBehavior,
    #[serde(default)]
    pub startup_behavior: StartupBehavior,
    #[serde(default = "default_true")]
    pub hover_preview_enabled: bool,
    #[serde(default = "default_true")]
    pub show_home_button: bool,
    #[serde(default)]
    pub show_bookmarks_bar: bool,
    #[serde(default = "default_true")]
    pub show_ram_pill: bool,
    #[serde(default)]
    pub tab_bar_position: TabBarPosition,
    #[serde(default = "default_true")]
    pub show_workspaces: bool,
    #[serde(default = "default_zoom_percent")]
    pub default_zoom_percent: u16,
    #[serde(default = "default_true")]
    pub password_autosave_enabled: bool,
    #[serde(default = "default_true")]
    pub general_autofill_enabled: bool,
    #[serde(default)]
    pub clear_history_on_exit: bool,
    #[serde(default = "default_true")]
    pub confirm_close_multiple_tabs: bool,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub download_dir: Option<String>,
    #[serde(default)]
    pub custom_search_url: Option<String>,
    #[serde(default)]
    pub custom_adblock_rules: Vec<String>,
    #[serde(default)]
    pub last_adblock_update_secs: u64,
    #[serde(default)]
    pub last_update_check_secs: u64,
    #[serde(default)]
    pub game_flow_mode: bool,
    #[serde(default)]
    pub animation_speed: AnimationSpeed,
    #[serde(default)]
    pub site_permissions: BTreeMap<String, BTreeMap<String, bool>>,
    #[serde(default)]
    pub window_x: Option<i32>,
    #[serde(default)]
    pub window_y: Option<i32>,
    #[serde(default)]
    pub window_w: Option<i32>,
    #[serde(default)]
    pub window_h: Option<i32>,
    #[serde(default)]
    pub window_maximized: bool,
    #[serde(default)]
    pub restore_once_after_update: bool,
    #[serde(default)]
    pub force_dark_domains: BTreeSet<String>,
    #[serde(default = "default_true")]
    pub ctrl_tab_mru: bool,
    #[serde(default)]
    pub sidebar_hover_expand: bool,
    #[serde(default)]
    pub omnibox_search_suggestions: bool,
    #[serde(default = "default_true")]
    pub onboarding_completed: bool,
    #[serde(default)]
    pub password_never_save_domains: BTreeSet<String>,
    #[serde(default)]
    pub gpu_acceleration: GpuAccelerationMode,
}

impl Default for Settings {
    fn default() -> Self {
        let mut never_sleep_domains = BTreeSet::new();
        never_sleep_domains.insert("labs.google".to_string());
        Self {
            theme: ThemeId::default(),
            search_engine: SearchEngine::Google,
            auto_sleep_minutes: 10,
            workspace_grace_seconds: 45,
            sidebar_expanded: false,
            adblock_enabled: true,
            adblock_paused_domains: BTreeSet::new(),
            never_sleep_domains,
            homepage_url: default_homepage_url(),
            new_tab_behavior: NewTabBehavior::AnvilHome,
            startup_behavior: StartupBehavior::RestoreSession,
            hover_preview_enabled: true,
            show_home_button: true,
            show_bookmarks_bar: false,
            show_ram_pill: true,
            tab_bar_position: TabBarPosition::Left,
            show_workspaces: true,
            default_zoom_percent: 100,
            password_autosave_enabled: true,
            general_autofill_enabled: true,
            clear_history_on_exit: false,
            confirm_close_multiple_tabs: true,
            auto_check_updates: true,
            download_dir: None,
            custom_search_url: None,
            custom_adblock_rules: Vec::new(),
            last_adblock_update_secs: 0,
            last_update_check_secs: 0,
            game_flow_mode: false,
            animation_speed: AnimationSpeed::Normal,
            site_permissions: BTreeMap::new(),
            window_x: None,
            window_y: None,
            window_w: None,
            window_h: None,
            window_maximized: false,
            restore_once_after_update: false,
            force_dark_domains: BTreeSet::new(),
            ctrl_tab_mru: true,
            sidebar_hover_expand: false,
            omnibox_search_suggestions: false,
            onboarding_completed: true,
            password_never_save_domains: BTreeSet::new(),
            gpu_acceleration: GpuAccelerationMode::Auto,
        }
    }
}

impl Settings {
    pub(crate) fn normalize_domain_key(domain: &str) -> Option<String> {
        let trimmed = domain.trim().trim_end_matches('.').to_ascii_lowercase();
        if trimmed.is_empty() {
            return None;
        }
        let canonical = trimmed
            .strip_prefix("www.")
            .filter(|rest| rest.contains('.'))
            .unwrap_or(&trimmed);
        (!canonical.is_empty()).then(|| canonical.to_string())
    }

    pub fn is_force_dark_domain(&self, domain: &str) -> bool {
        Self::normalize_domain_key(domain).is_some_and(|key| {
            self.force_dark_domains.contains(&key)
                || self.force_dark_domains.contains(&format!("www.{key}"))
        })
    }

    pub fn toggle_force_dark_domain(&mut self, domain: &str) -> bool {
        let Some(key) = Self::normalize_domain_key(domain) else {
            return false;
        };
        let legacy_www = format!("www.{key}");
        let removed_canon = self.force_dark_domains.remove(&key);
        let removed_www = self.force_dark_domains.remove(&legacy_www);
        if removed_canon || removed_www {
            false
        } else {
            self.force_dark_domains.insert(key);
            true
        }
    }

    pub fn is_password_never_save_domain(&self, domain: &str) -> bool {
        Self::normalize_domain_key(domain).is_some_and(|key| {
            self.password_never_save_domains.contains(&key)
                || self
                    .password_never_save_domains
                    .contains(&format!("www.{key}"))
        })
    }

    pub fn add_password_never_save_domain(&mut self, domain: &str) -> bool {
        let Some(key) = Self::normalize_domain_key(domain) else {
            return false;
        };
        self.password_never_save_domains
            .remove(&format!("www.{key}"));
        self.password_never_save_domains.insert(key)
    }

    pub fn remove_password_never_save_domain(&mut self, domain: &str) -> bool {
        let Some(key) = Self::normalize_domain_key(domain) else {
            return false;
        };
        let removed_canon = self.password_never_save_domains.remove(&key);
        let removed_www = self
            .password_never_save_domains
            .remove(&format!("www.{key}"));
        removed_canon || removed_www
    }

    pub fn default_zoom_factor(&self) -> f64 {
        (self.default_zoom_percent.clamp(50, 200) as f64) / 100.0
    }

    pub fn resolved_homepage_url(&self) -> String {
        let trimmed = self.homepage_url.trim();
        if let Some(internal) = canonical_internal_url(trimmed) {
            return internal.to_string();
        }
        if trimmed.eq_ignore_ascii_case("about:blank") {
            return "about:blank".to_string();
        }
        if let Ok(parsed) = url::Url::parse(trimmed) {
            match parsed.scheme() {
                "http" | "https" if parsed.host_str().is_some() => {
                    return parsed.to_string();
                }
                _ => {}
            }
        }
        "about:blank".to_string()
    }

    pub fn resolved_new_tab_url(&self) -> String {
        match self.new_tab_behavior {
            NewTabBehavior::AnvilHome => HOME_PAGE_URL.to_string(),
            NewTabBehavior::SameAsHomepage => self.resolved_homepage_url(),
            NewTabBehavior::Google => "https://www.google.com/".to_string(),
            NewTabBehavior::Blank => "about:blank".to_string(),
        }
    }

    /// Loads `settings.json`, or detects a brand-new install when `path` does not exist yet
    /// by returning defaults with `onboarding_completed = false`.
    pub fn load_or_detect_first_run(path: &Path) -> Self {
        if !path.exists() {
            return Self {
                onboarding_completed: false,
                ..Self::default()
            };
        }
        Self::load(path)
    }

    pub fn load(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        let stripped = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
        match serde_json::from_str(stripped) {
            Ok(settings) => settings,
            Err(_) => {
                let file_name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("settings.json");
                let backup_path = path.with_file_name(format!("{file_name}.bak"));
                let _ = std::fs::copy(path, backup_path);
                Self::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if path.is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "destination path is a directory",
            ));
        }

        let json = serde_json::to_string_pretty(self)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;

        atomic_write_bytes(path, json.as_bytes())
    }
}

pub(crate) fn atomic_write_bytes(path: &Path, data: &[u8]) -> std::io::Result<()> {
    atomic_write_bytes_impl(path, data, true)
}

/// Atomic temp-file replace WITHOUT `sync_all()` or `MOVEFILE_WRITE_THROUGH`.
/// Used for disposable cache files (e.g. favicons, preview thumbnails) so physical disk
/// flushes never stall the UI or worker threads.
pub(crate) fn atomic_write_bytes_no_sync(path: &Path, data: &[u8]) -> std::io::Result<()> {
    atomic_write_bytes_impl(path, data, false)
}

fn atomic_write_bytes_impl(path: &Path, data: &[u8], durable: bool) -> std::io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;

    if path.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "destination path is a directory",
        ));
    }

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let file_stem = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("atomic.tmp");

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
    let tmp_path = write_unique_temp_file(parent, file_stem, nanos, &TEMP_COUNTER, data, durable)?;
    replace_file_atomically(&tmp_path, path, durable)
}

fn write_unique_temp_file(
    parent: &Path,
    file_stem: &str,
    nonce: u128,
    counter: &AtomicU64,
    bytes: &[u8],
    durable: bool,
) -> std::io::Result<PathBuf> {
    let pid = std::process::id();
    let mut last_err = None;

    for _ in 0..16 {
        let seq = counter.fetch_add(1, Ordering::Relaxed);
        let tmp_path = parent.join(format!(".{file_stem}.{pid}.{nonce}.{seq}.tmp"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
        {
            Ok(mut file) => {
                let write_res = if durable {
                    file.write_all(bytes).and_then(|()| file.sync_all())
                } else {
                    file.write_all(bytes)
                };
                if let Err(err) = write_res {
                    drop(file);
                    let _ = std::fs::remove_file(&tmp_path);
                    return Err(err);
                }
                return Ok(tmp_path);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                last_err = Some(err);
            }
            Err(err) => return Err(err),
        }
    }

    Err(last_err.unwrap_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "exhausted unique temporary file attempts",
        )
    }))
}

#[cfg(windows)]
fn replace_file_atomically(tmp_path: &Path, dest_path: &Path, durable: bool) -> std::io::Result<()> {
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION};
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    use windows_core::HSTRING;

    if dest_path.is_dir() {
        let _ = std::fs::remove_file(tmp_path);
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "destination path is a directory",
        ));
    }

    let src = HSTRING::from(tmp_path.as_os_str());
    let dst = HSTRING::from(dest_path.as_os_str());
    let flags = if durable {
        MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH
    } else {
        MOVEFILE_REPLACE_EXISTING
    };

    for attempt in 0..5 {
        let res = unsafe { MoveFileExW(&src, &dst, flags) };
        if res.is_ok() {
            return Ok(());
        }
        let err = std::io::Error::last_os_error();
        let retryable = matches!(
            err.raw_os_error(),
            Some(code)
                if code == ERROR_SHARING_VIOLATION.0 as i32
                    || code == ERROR_ACCESS_DENIED.0 as i32
        );
        if retryable && attempt < 4 {
            std::thread::sleep(Duration::from_millis(15));
            continue;
        }
        let _ = std::fs::remove_file(tmp_path);
        return Err(err);
    }

    let _ = std::fs::remove_file(tmp_path);
    Err(std::io::Error::other("atomic replace failed"))
}

#[cfg(not(windows))]
fn replace_file_atomically(tmp_path: &Path, dest_path: &Path, _durable: bool) -> std::io::Result<()> {
    if dest_path.is_dir() {
        let _ = std::fs::remove_file(tmp_path);
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "destination path is a directory",
        ));
    }
    if let Err(err) = std::fs::rename(tmp_path, dest_path) {
        let _ = std::fs::remove_file(tmp_path);
        return Err(err);
    }
    Ok(())
}

pub(crate) enum DiskIoOp {
    SaveSettings(PathBuf, Vec<u8>),
    SaveSession(PathBuf, Vec<u8>),
    SaveFavicon {
        path: PathBuf,
        bytes: Vec<u8>,
    },
    RunTask(Box<dyn FnOnce() + Send + 'static>),
    Flush(mpsc::Sender<()>),
}

/// Lightweight single-thread coalescing background disk I/O worker for `settings.json`,
/// `session.json`, disposable favicon cache writes, and off-UI-thread favicon decodes.
pub(crate) struct DiskIoWorker {
    tx: Option<mpsc::Sender<DiskIoOp>>,
    abort_queued_saves: Arc<AtomicBool>,
}

impl DiskIoWorker {
    pub(crate) fn new() -> Self {
        let (tx, rx) = mpsc::channel::<DiskIoOp>();
        let abort_queued_saves = Arc::new(AtomicBool::new(false));
        let abort_worker = Arc::clone(&abort_queued_saves);
        let spawned = std::thread::Builder::new()
            .name("anvil-disk-io".to_string())
            .spawn(move || {
                while let Ok(first) = rx.recv() {
                    let mut latest_settings: BTreeMap<PathBuf, Vec<u8>> = BTreeMap::new();
                    let mut latest_session: BTreeMap<PathBuf, Vec<u8>> = BTreeMap::new();
                    let mut latest_favicons: HashMap<PathBuf, Vec<u8>> = HashMap::new();
                    let mut tasks: Vec<Box<dyn FnOnce() + Send + 'static>> = Vec::new();
                    let mut flush_waiters: Vec<mpsc::Sender<()>> = Vec::new();

                    let mut ingest = |op: DiskIoOp| match op {
                        DiskIoOp::SaveSettings(p, b) => {
                            latest_settings.insert(p, b);
                        }
                        DiskIoOp::SaveSession(p, b) => {
                            latest_session.insert(p, b);
                        }
                        DiskIoOp::SaveFavicon { path, bytes } => {
                            latest_favicons.insert(path, bytes);
                        }
                        DiskIoOp::RunTask(f) => tasks.push(f),
                        DiskIoOp::Flush(done) => flush_waiters.push(done),
                    };

                    ingest(first);
                    while let Ok(next) = rx.try_recv() {
                        ingest(next);
                    }

                    for (path, bytes) in latest_settings {
                        if !abort_worker.load(Ordering::Acquire) {
                            let _ = atomic_write_bytes(&path, &bytes);
                        }
                    }
                    for (path, bytes) in latest_session {
                        if !abort_worker.load(Ordering::Acquire) {
                            let _ = atomic_write_bytes(&path, &bytes);
                        }
                    }
                    for (path, bytes) in latest_favicons {
                        let _ = atomic_write_bytes_no_sync(&path, &bytes);
                    }
                    for task in tasks {
                        task();
                    }
                    for waiter in flush_waiters {
                        let _ = waiter.send(());
                    }
                }
            });
        Self {
            tx: spawned.ok().map(|_| tx),
            abort_queued_saves,
        }
    }

    pub(crate) fn abort_queued_saves(&self) {
        self.abort_queued_saves.store(true, Ordering::Release);
    }

    pub(crate) fn save_settings(&self, path: PathBuf, bytes: Vec<u8>) {
        if let Some(ref tx) = self.tx {
            if tx.send(DiskIoOp::SaveSettings(path.clone(), bytes.clone())).is_err() {
                let _ = atomic_write_bytes(&path, &bytes);
            }
        } else {
            let _ = atomic_write_bytes(&path, &bytes);
        }
    }

    pub(crate) fn save_session(&self, path: PathBuf, bytes: Vec<u8>) {
        if let Some(ref tx) = self.tx {
            if tx.send(DiskIoOp::SaveSession(path.clone(), bytes.clone())).is_err() {
                let _ = atomic_write_bytes(&path, &bytes);
            }
        } else {
            let _ = atomic_write_bytes(&path, &bytes);
        }
    }

    #[allow(dead_code)]
    pub(crate) fn save_favicon(&self, path: PathBuf, bytes: Vec<u8>) {
        if let Some(ref tx) = self.tx {
            let _ = tx.send(DiskIoOp::SaveFavicon { path, bytes });
        } else {
            let _ = atomic_write_bytes_no_sync(&path, &bytes);
        }
    }

    pub(crate) fn run_task(&self, task: impl FnOnce() + Send + 'static) {
        if let Some(ref tx) = self.tx {
            let _ = tx.send(DiskIoOp::RunTask(Box::new(task)));
        } else {
            task();
        }
    }

    pub(crate) fn flush_timeout(&self, timeout: Duration) {
        if let Some(ref tx) = self.tx {
            let (done_tx, done_rx) = mpsc::channel();
            if tx.send(DiskIoOp::Flush(done_tx)).is_ok() {
                let _ = done_rx.recv_timeout(timeout);
            }
        }
    }
}

impl Drop for DiskIoWorker {
    fn drop(&mut self) {
        self.tx.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "anvil_browser_config_test_{label}_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn app_paths_structure_and_ensure_dirs_work() {
        let base = temp_dir("paths");
        let paths = AppPaths::from_base(base.clone());
        assert_eq!(paths.root(), base);
        assert_eq!(paths.settings_file(), base.join("settings.json"));
        assert_eq!(paths.session_file(), base.join("session.json"));
        assert_eq!(paths.db_file(), base.join("browser.db"));
        assert_eq!(
            paths.webview_profile_dir(),
            base.join("Profiles").join("Default").join("WebView2")
        );
        assert_eq!(paths.previews_dir(), base.join("cache").join("previews"));
        assert_eq!(paths.favicons_dir(), base.join("cache").join("favicons"));
        assert_eq!(paths.filters_dir(), base.join("filters"));

        paths.ensure_dirs().unwrap();
        assert!(paths.webview_profile_dir().is_dir());
        assert!(paths.previews_dir().is_dir());
        assert!(paths.favicons_dir().is_dir());
        assert!(paths.filters_dir().is_dir());

        let default_paths = AppPaths::default_windows();
        let name = default_paths
            .root()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string();
        assert!(name == "AnvilBrowser" || name == ".anvil-browser");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn search_engine_names_and_utf8_percent_encoding() {
        assert_eq!(SearchEngine::Google.name(), "Google");
        assert_eq!(SearchEngine::DuckDuckGo.name(), "DuckDuckGo");
        assert_eq!(SearchEngine::Brave.name(), "Brave");
        assert_eq!(SearchEngine::Bing.name(), "Bing");

        let google = SearchEngine::Google.search_url("şekerleme tarifi");
        assert!(google.starts_with("https://www.google.com/search?q="));
        assert!(google.contains("%C5%9Fekerleme"));
        assert!(!google.contains('ş'));
        assert!(!google.contains(' '));

        let ddg = SearchEngine::DuckDuckGo.search_url("rust & sqlite");
        assert!(ddg.starts_with("https://duckduckgo.com/?q="));
        assert!(ddg.contains("%26"));

        assert!(SearchEngine::Brave
            .search_url("anvil")
            .starts_with("https://search.brave.com/search?q="));
        assert!(SearchEngine::Bing
            .search_url("anvil")
            .starts_with("https://www.bing.com/search?q="));
    }

    #[test]
    fn settings_defaults_match_spec() {
        let s = Settings::default();
        assert_eq!(s.theme, ThemeId::SunsetGlass);
        assert_eq!(s.search_engine, SearchEngine::Google);
        assert_eq!(s.auto_sleep_minutes, 10);
        assert_eq!(s.workspace_grace_seconds, 45);
        assert!(!s.sidebar_expanded);
        assert!(s.adblock_enabled);
        assert!(s.adblock_paused_domains.is_empty());
        assert!(s.never_sleep_domains.contains("labs.google"));
        assert_eq!(s.homepage_url, HOME_PAGE_URL);
        assert_eq!(s.new_tab_behavior, NewTabBehavior::AnvilHome);
        assert_eq!(s.startup_behavior, StartupBehavior::RestoreSession);
        assert!(s.hover_preview_enabled);
        assert!(s.show_home_button);
        assert!(!s.show_bookmarks_bar);
        assert!(s.show_ram_pill);
        assert_eq!(s.tab_bar_position, TabBarPosition::Left);
        assert!(s.show_workspaces);
        assert_eq!(s.default_zoom_percent, 100);
        assert!((s.default_zoom_factor() - 1.0).abs() < f64::EPSILON);
        assert!(s.password_autosave_enabled);
        assert!(s.general_autofill_enabled);
        assert!(!s.clear_history_on_exit);
        assert!(s.auto_check_updates);
        assert_eq!(s.download_dir, None);
        assert_eq!(s.custom_search_url, None);
        assert!(s.custom_adblock_rules.is_empty());
        assert_eq!(s.last_adblock_update_secs, 0);
        assert_eq!(s.last_update_check_secs, 0);
        assert!(!s.game_flow_mode);
        assert_eq!(s.animation_speed, AnimationSpeed::Normal);
        assert!(s.site_permissions.is_empty());
        assert_eq!(s.window_x, None);
        assert_eq!(s.window_y, None);
        assert_eq!(s.window_w, None);
        assert_eq!(s.window_h, None);
        assert!(!s.window_maximized);
    }

    #[test]
    fn settings_internal_urls_and_wave2_fields_roundtrip() {
        let mut s = Settings::default();
        for route in [
            HOME_PAGE_URL,
            SETTINGS_PAGE_URL,
            PASSWORDS_PAGE_URL,
            HISTORY_PAGE_URL,
            DOWNLOADS_PAGE_URL,
            CRASH_PAGE_URL,
        ] {
            assert!(is_internal_url(route));
            s.homepage_url = format!("  {}  ", route.to_ascii_uppercase());
            assert_eq!(s.resolved_homepage_url(), route);
        }
        s.custom_search_url = Some("https://kagi.com/search?q={query}".to_string());
        s.custom_adblock_rules = vec!["||ads.example^".to_string()];
        s.last_adblock_update_secs = 123_456;
        s.last_update_check_secs = 654_321;
        s.game_flow_mode = true;
        s.site_permissions
            .entry("meet.google.com".to_string())
            .or_default()
            .insert("microphone".to_string(), true);
        s.window_x = Some(100);
        s.window_y = Some(50);
        s.window_w = Some(1280);
        s.window_h = Some(800);
        s.window_maximized = true;

        let encoded = serde_json::to_string(&s).unwrap();
        let decoded: Settings = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, s);
    }

    #[test]
    fn settings_v2_fields_defaults_zoom_clamp_and_roundtrip() {
        let mut s = Settings {
            tab_bar_position: TabBarPosition::Top,
            show_workspaces: false,
            default_zoom_percent: 125,
            password_autosave_enabled: false,
            general_autofill_enabled: false,
            clear_history_on_exit: true,
            auto_check_updates: false,
            download_dir: Some(r"C:\Users\Test\Downloads".to_string()),
            ..Default::default()
        };
        assert!((s.default_zoom_factor() - 1.25).abs() < f64::EPSILON);

        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains("\"tab_bar_position\":\"top\""));
        let decoded: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, s);

        s.tab_bar_position = TabBarPosition::Left;
        let json_left = serde_json::to_string(&s).unwrap();
        assert!(json_left.contains("\"tab_bar_position\":\"left\""));
        assert_eq!(
            serde_json::from_str::<Settings>(&json_left)
                .unwrap()
                .tab_bar_position,
            TabBarPosition::Left
        );

        s.default_zoom_percent = 10;
        assert!((s.default_zoom_factor() - 0.50).abs() < f64::EPSILON);
        s.default_zoom_percent = 400;
        assert!((s.default_zoom_factor() - 2.00).abs() < f64::EPSILON);

        // Missing new fields fall back to safe defaults cleanly.
        let legacy: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.tab_bar_position, TabBarPosition::Left);
        assert!(legacy.show_workspaces);
        assert_eq!(legacy.default_zoom_percent, 100);
        assert!(legacy.password_autosave_enabled);
        assert!(legacy.general_autofill_enabled);
        assert!(!legacy.clear_history_on_exit);
        assert!(legacy.auto_check_updates);
        assert_eq!(legacy.download_dir, None);
    }

    #[test]
    fn settings_resolved_urls_sanitize_and_upgrade_legacy_json() {
        let mut s = Settings::default();
        assert_eq!(s.resolved_homepage_url(), HOME_PAGE_URL);
        assert_eq!(s.resolved_new_tab_url(), HOME_PAGE_URL);

        s.homepage_url = "  ANVIL://HOME ".to_string();
        assert_eq!(s.resolved_homepage_url(), HOME_PAGE_URL);

        s.homepage_url = "https://example.com/start".to_string();
        assert_eq!(s.resolved_homepage_url(), "https://example.com/start");
        s.homepage_url = "https://example.com/\r\nstart\tpath".to_string();
        assert_eq!(s.resolved_homepage_url(), "https://example.com/startpath");
        s.new_tab_behavior = NewTabBehavior::SameAsHomepage;
        assert_eq!(s.resolved_new_tab_url(), "https://example.com/startpath");

        assert_eq!(
            canonical_internal_url("anvil://settings/#gorunum"),
            Some(SETTINGS_PAGE_URL)
        );
        assert_eq!(
            canonical_internal_url("ANVIL://HOME/"),
            Some(HOME_PAGE_URL)
        );
        assert_eq!(
            canonical_internal_url("anvil://passwords#top"),
            Some(PASSWORDS_PAGE_URL)
        );

        s.homepage_url = "http://localhost:3000/".to_string();
        assert_eq!(s.resolved_homepage_url(), "http://localhost:3000/");

        for unsafe_url in [
            "",
            "javascript:alert(1)",
            "data:text/html,<script>1</script>",
            "file:///C:/Windows/System32",
            "about:blank",
            "not a url",
        ] {
            s.homepage_url = unsafe_url.to_string();
            assert_eq!(s.resolved_homepage_url(), "about:blank", "url={unsafe_url:?}");
        }

        s.new_tab_behavior = NewTabBehavior::Google;
        assert_eq!(s.resolved_new_tab_url(), "https://www.google.com/");
        s.new_tab_behavior = NewTabBehavior::Blank;
        assert_eq!(s.resolved_new_tab_url(), "about:blank");

        // Legacy v0.1.0 settings.json without any new fields upgrades cleanly with defaults.
        let legacy_json = r#"{
            "theme": "MidnightShield",
            "search_engine": "Brave",
            "auto_sleep_minutes": 15,
            "workspace_grace_seconds": 30,
            "sidebar_expanded": true,
            "adblock_enabled": false,
            "adblock_paused_domains": ["example.com"],
            "never_sleep_domains": ["labs.google"]
        }"#;
        let upgraded: Settings = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(upgraded.theme, ThemeId::SwissNocturne);
        assert_eq!(upgraded.search_engine, SearchEngine::Brave);
        assert_eq!(upgraded.auto_sleep_minutes, 15);
        assert_eq!(upgraded.homepage_url, HOME_PAGE_URL);
        assert_eq!(upgraded.new_tab_behavior, NewTabBehavior::AnvilHome);
        assert_eq!(upgraded.startup_behavior, StartupBehavior::RestoreSession);
        assert!(upgraded.hover_preview_enabled);
        assert!(upgraded.show_home_button);
        assert!(upgraded.show_ram_pill);
    }

    #[test]
    fn settings_save_atomic_overwrite_and_load_roundtrip() {
        let dir = temp_dir("save_load");
        let file = dir.join("nested").join("settings.json");

        let mut first = Settings {
            theme: ThemeId::SwissNocturne,
            auto_sleep_minutes: 20,
            ..Default::default()
        };
        first.adblock_paused_domains.insert("example.com".to_string());
        first.save(&file).unwrap();
        assert_eq!(Settings::load(&file), first);

        let mut second = first.clone();
        second.theme = ThemeId::SwissInk;
        second.search_engine = SearchEngine::DuckDuckGo;
        second.sidebar_expanded = true;
        second.save(&file).unwrap();
        assert_eq!(Settings::load(&file), second);

        let entries: Vec<_> = std::fs::read_dir(file.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].file_name(), "settings.json");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_load_handles_missing_corrupt_partial_and_bom_json() {
        let dir = temp_dir("fallback");
        let missing = dir.join("missing.json");
        assert_eq!(Settings::load(&missing), Settings::default());

        let corrupt = dir.join("corrupt.json");
        std::fs::write(&corrupt, "{not valid json").unwrap();
        assert_eq!(Settings::load(&corrupt), Settings::default());
        assert_eq!(
            std::fs::read_to_string(dir.join("corrupt.json.bak")).unwrap(),
            "{not valid json"
        );

        let partial = dir.join("partial.json");
        std::fs::write(&partial, r#"{"auto_sleep_minutes": 30}"#).unwrap();
        let loaded = Settings::load(&partial);
        assert_eq!(loaded.auto_sleep_minutes, 30);
        assert_eq!(loaded.theme, ThemeId::SunsetGlass);
        assert_eq!(loaded.workspace_grace_seconds, 45);
        assert!(loaded.adblock_enabled);
        assert!(loaded.never_sleep_domains.contains("labs.google"));

        let bom = dir.join("bom.json");
        std::fs::write(&bom, "\u{feff}{\"auto_sleep_minutes\": 30}").unwrap();
        let bom_loaded = Settings::load(&bom);
        assert_eq!(bom_loaded.auto_sleep_minutes, 30);
        assert!(bom_loaded.never_sleep_domains.contains("labs.google"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_save_survives_stale_tmp_and_rejects_directory_dest() {
        let dir = temp_dir("stale_tmp");
        let file = dir.join("settings.json");
        let stale = dir.join(format!(".settings.json.{}.0.0.tmp", std::process::id()));
        std::fs::write(&stale, "stale").unwrap();

        let settings = Settings::default();
        settings.save(&file).unwrap();
        assert_eq!(Settings::load(&file), settings);

        // Force deterministic AlreadyExists collisions on attempts 0 and 1, verifying retry to 2.
        let pid = std::process::id();
        let fixed_nonce = 999_999u128;
        for seq_guess in 0..2u64 {
            let p = dir.join(format!(".probe.{pid}.{fixed_nonce}.{seq_guess}.tmp"));
            std::fs::write(&p, "collision").unwrap();
        }
        let test_counter = AtomicU64::new(0);
        let created =
            write_unique_temp_file(&dir, "probe", fixed_nonce, &test_counter, b"{}", true).unwrap();
        assert_eq!(
            created,
            dir.join(format!(".probe.{pid}.{fixed_nonce}.2.tmp"))
        );
        assert!(created.exists());

        // Destination directory guard must fail without clobbering the directory.
        let dest_dir = dir.join("existing_dir");
        std::fs::create_dir_all(&dest_dir).unwrap();
        assert!(settings.save(&dest_dir).is_err());
        assert!(dest_dir.is_dir());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_migrates_all_ten_legacy_theme_ids_and_unknown_strings() {
        let cases = [
            ("liquid-glass", ThemeId::SunsetGlass),
            ("aurora-glass", ThemeId::SunsetGlass),
            ("IndigoEmber", ThemeId::SunsetGlass),
            ("FrostedGlass", ThemeId::DawnApricotGlass),
            ("GraphiteAmber", ThemeId::VelvetEspressoGlass),
            ("OledCarbon", ThemeId::SwissNocturne),
            ("MidnightShield", ThemeId::SwissNocturne),
            ("StudioCanvas", ThemeId::SwissNocturne),
            ("NordicTeal", ThemeId::SwissNewsprint),
            ("SwissMono", ThemeId::SwissInk),
            ("completely-unknown-theme", ThemeId::SunsetGlass),
            ("swiss-ink", ThemeId::SwissInk),
            ("swiss-nocturne", ThemeId::SwissNocturne),
            ("swiss-blueprint", ThemeId::SwissBlueprint),
            ("swiss-newsprint", ThemeId::SwissNewsprint),
            ("sunset-glass", ThemeId::SunsetGlass),
            ("dawn-apricot-glass", ThemeId::DawnApricotGlass),
            ("velvet-espresso-glass", ThemeId::VelvetEspressoGlass),
            ("dusk-split-glass", ThemeId::DuskSplitGlass),
        ];
        for (raw, expected) in cases {
            let json = format!(r#"{{"theme": "{raw}", "auto_sleep_minutes": 17}}"#);
            let parsed: Settings = serde_json::from_str(&json).expect("legacy JSON must load");
            assert_eq!(parsed.theme, expected, "raw={raw}");
            assert_eq!(parsed.auto_sleep_minutes, 17, "settings wiped for raw={raw}");
        }
    }

    #[test]
    fn animation_speed_serde_roundtrip_scales_and_legacy_default() {
        let cases = [
            (AnimationSpeed::Off, "\"off\"", 0.0f32, "Kapalı"),
            (AnimationSpeed::Fast, "\"fast\"", 0.6f32, "Hızlı"),
            (AnimationSpeed::Normal, "\"normal\"", 1.0f32, "Normal"),
            (AnimationSpeed::Smooth, "\"smooth\"", 1.45f32, "Akıcı"),
            (AnimationSpeed::Cinematic, "\"cinematic\"", 1.95f32, "Sinematik"),
        ];
        for (speed, expected_json, expected_scale, expected_label) in cases {
            assert_eq!(serde_json::to_string(&speed).unwrap(), expected_json);
            assert_eq!(serde_json::from_str::<AnimationSpeed>(expected_json).unwrap(), speed);
            assert!((speed.duration_scale() - expected_scale).abs() < 1e-5);
            assert_eq!(speed.label_tr(), expected_label);

            let s = Settings {
                animation_speed: speed,
                ..Default::default()
            };
            let encoded = serde_json::to_string(&s).unwrap();
            let decoded: Settings = serde_json::from_str(&encoded).unwrap();
            assert_eq!(decoded.animation_speed, speed);
        }

        let legacy: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.animation_speed, AnimationSpeed::Normal);
    }

    #[test]
    fn settings_null_and_non_string_theme_preserve_other_settings() {
        for bad_theme in ["null", "123", "true", "{}", "[]"] {
            let json = format!(r#"{{"theme": {bad_theme}, "auto_sleep_minutes": 25}}"#);
            let parsed: Settings =
                serde_json::from_str(&json).expect("non-string theme JSON must load");
            assert_eq!(parsed.theme, ThemeId::SunsetGlass, "theme={bad_theme}");
            assert_eq!(
                parsed.auto_sleep_minutes, 25,
                "settings wiped for theme={bad_theme}"
            );
        }
    }

    #[test]
    fn disk_io_worker_coalesces_writes_and_flushes_cleanly() {
        let dir = temp_dir("disk_io");
        let settings_p = dir.join("settings.json");
        let session_p = dir.join("session.json");
        let favicon_p = dir.join("fav.png");

        let worker = DiskIoWorker::new();
        for i in 0..20u32 {
            worker.save_settings(settings_p.clone(), format!("{{\"n\":{i}}}").into_bytes());
            worker.save_session(session_p.clone(), format!("{{\"s\":{i}}}").into_bytes());
            worker.save_favicon(favicon_p.clone(), vec![i as u8; 16]);
        }
        worker.flush_timeout(Duration::from_secs(5));

        assert_eq!(std::fs::read_to_string(&settings_p).unwrap(), "{\"n\":19}");
        assert_eq!(std::fs::read_to_string(&session_p).unwrap(), "{\"s\":19}");
        assert_eq!(std::fs::read(&favicon_p).unwrap(), vec![19u8; 16]);

        drop(worker);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn disk_io_worker_abort_queued_saves_prevents_stale_exit_overwrite() {
        let dir = temp_dir("disk_io_abort");
        let settings_p = dir.join("settings.json");
        let session_p = dir.join("session.json");

        let (gate_tx, gate_rx) = mpsc::channel::<()>();
        let worker = DiskIoWorker::new();
        // Hold worker inside a task so queued stale saves stay pending behind it.
        worker.run_task(move || {
            let _ = gate_rx.recv_timeout(Duration::from_secs(2));
        });
        worker.save_settings(settings_p.clone(), b"{\"stale\":true}".to_vec());
        worker.save_session(session_p.clone(), b"{\"stale\":true}".to_vec());

        // Simulate exit path: abort queued saves, write final sync state, then release worker.
        worker.abort_queued_saves();
        atomic_write_bytes(&settings_p, b"{\"final\":true}").unwrap();
        atomic_write_bytes(&session_p, b"{\"final\":true}").unwrap();
        let _ = gate_tx.send(());
        worker.flush_timeout(Duration::from_secs(5));

        assert_eq!(std::fs::read_to_string(&settings_p).unwrap(), "{\"final\":true}");
        assert_eq!(std::fs::read_to_string(&session_p).unwrap(), "{\"final\":true}");

        drop(worker);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_once_after_update_defaults_false_and_roundtrips() {
        assert!(!Settings::default().restore_once_after_update);
        let legacy: Settings = serde_json::from_str("{}").unwrap();
        assert!(!legacy.restore_once_after_update);

        let updated = Settings {
            restore_once_after_update: true,
            ..Default::default()
        };
        let encoded = serde_json::to_string(&updated).unwrap();
        let decoded: Settings = serde_json::from_str(&encoded).unwrap();
        assert!(decoded.restore_once_after_update);
    }

    #[test]
    fn disk_io_worker_preserves_distinct_paths_in_same_batch() {
        let dir = temp_dir("disk_io_multi_path");
        let settings_a = dir.join("settings_a.json");
        let settings_b = dir.join("settings_b.json");
        let session_a = dir.join("session_a.json");
        let session_b = dir.join("session_b.json");

        let (gate_tx, gate_rx) = mpsc::channel::<()>();
        let worker = DiskIoWorker::new();
        // Hold worker so all writes queue into the same batch.
        worker.run_task(move || {
            let _ = gate_rx.recv_timeout(Duration::from_secs(2));
        });
        worker.save_settings(settings_a.clone(), b"{\"a\":1}".to_vec());
        worker.save_settings(settings_b.clone(), b"{\"b\":1}".to_vec());
        worker.save_settings(settings_a.clone(), b"{\"a\":2}".to_vec());
        worker.save_session(session_a.clone(), b"{\"sa\":1}".to_vec());
        worker.save_session(session_b.clone(), b"{\"sb\":1}".to_vec());
        worker.save_session(session_b.clone(), b"{\"sb\":2}".to_vec());

        let _ = gate_tx.send(());
        worker.flush_timeout(Duration::from_secs(5));

        assert_eq!(std::fs::read_to_string(&settings_a).unwrap(), "{\"a\":2}");
        assert_eq!(std::fs::read_to_string(&settings_b).unwrap(), "{\"b\":1}");
        assert_eq!(std::fs::read_to_string(&session_a).unwrap(), "{\"sa\":1}");
        assert_eq!(std::fs::read_to_string(&session_b).unwrap(), "{\"sb\":2}");

        drop(worker);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn force_dark_domains_toggle_normalize_and_serde_roundtrip() {
        let mut s = Settings::default();
        assert!(s.force_dark_domains.is_empty());
        assert!(!s.is_force_dark_domain("example.com"));
        assert!(!s.toggle_force_dark_domain("   "));

        assert!(s.toggle_force_dark_domain("  Example.COM  "));
        assert!(s.is_force_dark_domain("example.com"));
        assert!(s.is_force_dark_domain("EXAMPLE.COM"));
        assert!(s.force_dark_domains.contains("example.com"));

        let encoded = serde_json::to_string(&s).unwrap();
        let decoded: Settings = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded.force_dark_domains, s.force_dark_domains);

        assert!(!s.toggle_force_dark_domain("EXAMPLE.COM"));
        assert!(!s.is_force_dark_domain("example.com"));

        // Toggling on example.com and toggling off from www.example.com works seamlessly.
        assert!(s.toggle_force_dark_domain("example.com."));
        assert!(s.is_force_dark_domain("www.example.com"));
        assert!(s.is_force_dark_domain("WWW.EXAMPLE.COM."));
        assert!(!s.toggle_force_dark_domain("www.example.com"));
        assert!(!s.is_force_dark_domain("example.com"));
        assert!(s.force_dark_domains.is_empty());

        // Legacy persisted "www.example.com" entry is recognized and cleanly cleared on toggle-off.
        s.force_dark_domains.insert("www.example.com".to_string());
        assert!(s.is_force_dark_domain("example.com"));
        assert!(!s.toggle_force_dark_domain("example.com"));
        assert!(s.force_dark_domains.is_empty());

        // Single-label remainder after "www." ("www.com") is preserved as-is.
        assert!(s.toggle_force_dark_domain("www.com"));
        assert!(s.force_dark_domains.contains("www.com"));
        assert!(!s.toggle_force_dark_domain("www.com"));

        // Legacy settings JSON without force_dark_domains defaults to empty.
        let legacy: Settings = serde_json::from_str("{}").unwrap();
        assert!(legacy.force_dark_domains.is_empty());
    }

    #[test]
    fn v010_settings_defaults_first_run_detection_and_password_never_save_domains() {
        let s = Settings::default();
        assert!(s.ctrl_tab_mru);
        assert!(!s.sidebar_hover_expand);
        assert!(!s.omnibox_search_suggestions);
        assert!(s.onboarding_completed);
        assert!(s.password_never_save_domains.is_empty());

        // Legacy settings.json deserializes with onboarding_completed == true and safe defaults.
        let legacy: Settings = serde_json::from_str(r#"{"auto_sleep_minutes": 15}"#).unwrap();
        assert!(legacy.ctrl_tab_mru);
        assert!(!legacy.sidebar_hover_expand);
        assert!(!legacy.omnibox_search_suggestions);
        assert!(legacy.onboarding_completed);
        assert!(legacy.password_never_save_domains.is_empty());

        // Fresh install (missing file) sets onboarding_completed = false.
        let dir = temp_dir("first_run");
        let missing = dir.join("settings.json");
        let fresh = Settings::load_or_detect_first_run(&missing);
        assert!(!fresh.onboarding_completed);
        assert!(fresh.ctrl_tab_mru);

        // Existing legacy file on disk keeps onboarding_completed = true.
        std::fs::write(&missing, r#"{"auto_sleep_minutes": 20}"#).unwrap();
        let upgraded = Settings::load_or_detect_first_run(&missing);
        assert!(upgraded.onboarding_completed);
        assert_eq!(upgraded.auto_sleep_minutes, 20);

        // password_never_save_domains canonical normalization & roundtrip.
        let mut s2 = Settings::default();
        assert!(!s2.add_password_never_save_domain("   "));
        assert!(s2.add_password_never_save_domain("WWW.Example.COM."));
        assert!(s2.is_password_never_save_domain("example.com"));
        assert!(s2.is_password_never_save_domain("www.example.com"));
        assert!(!s2.add_password_never_save_domain("example.com"));
        let json = serde_json::to_string(&s2).unwrap();
        let decoded: Settings = serde_json::from_str(&json).unwrap();
        assert!(decoded.is_password_never_save_domain("example.com"));
        assert!(s2.remove_password_never_save_domain("WWW.EXAMPLE.COM"));
        assert!(!s2.is_password_never_save_domain("example.com"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
