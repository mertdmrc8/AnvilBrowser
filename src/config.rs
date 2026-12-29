use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::theme::ThemeId;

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeId,
    pub search_engine: SearchEngine,
    pub auto_sleep_minutes: u32,
    pub workspace_grace_seconds: u32,
    pub sidebar_expanded: bool,
    pub adblock_enabled: bool,
    pub adblock_paused_domains: BTreeSet<String>,
    pub never_sleep_domains: BTreeSet<String>,
}

impl Default for Settings {
    fn default() -> Self {
        let mut never_sleep_domains = BTreeSet::new();
        never_sleep_domains.insert("labs.google".to_string());
        Self {
            theme: ThemeId::OledCarbon,
            search_engine: SearchEngine::Google,
            auto_sleep_minutes: 10,
            workspace_grace_seconds: 45,
            sidebar_expanded: false,
            adblock_enabled: true,
            adblock_paused_domains: BTreeSet::new(),
            never_sleep_domains,
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent)?;

        let json = serde_json::to_string_pretty(self)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;

        static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let file_stem = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("settings.json");
        let tmp_path = parent.join(format!(".{file_stem}.{}.{seq}.tmp", std::process::id()));

        {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp_path)?;
            if let Err(err) = file
                .write_all(json.as_bytes())
                .and_then(|()| file.sync_all())
            {
                drop(file);
                let _ = std::fs::remove_file(&tmp_path);
                return Err(err);
            }
        }

        replace_file_atomically(&tmp_path, path, parent, file_stem, seq)
    }
}

fn replace_file_atomically(
    tmp_path: &Path,
    dest_path: &Path,
    parent: &Path,
    file_stem: &str,
    seq: u64,
) -> std::io::Result<()> {
    match std::fs::rename(tmp_path, dest_path) {
        Ok(()) => Ok(()),
        Err(rename_err) => {
            // On Windows, renaming over an existing file can fail on some filesystems or locks;
            // swap through a temporary backup so the destination is never lost on failure.
            if dest_path.exists() {
                let bak_path =
                    parent.join(format!(".{file_stem}.{}.{seq}.bak", std::process::id()));
                let _ = std::fs::remove_file(&bak_path);
                if std::fs::rename(dest_path, &bak_path).is_ok() {
                    match std::fs::rename(tmp_path, dest_path) {
                        Ok(()) => {
                            let _ = std::fs::remove_file(&bak_path);
                            return Ok(());
                        }
                        Err(err) => {
                            let _ = std::fs::rename(&bak_path, dest_path);
                            let _ = std::fs::remove_file(tmp_path);
                            return Err(err);
                        }
                    }
                }
            }
            let _ = std::fs::remove_file(tmp_path);
            Err(rename_err)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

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
        assert_eq!(s.theme, ThemeId::OledCarbon);
        assert_eq!(s.search_engine, SearchEngine::Google);
        assert_eq!(s.auto_sleep_minutes, 10);
        assert_eq!(s.workspace_grace_seconds, 45);
        assert!(!s.sidebar_expanded);
        assert!(s.adblock_enabled);
        assert!(s.adblock_paused_domains.is_empty());
        assert!(s.never_sleep_domains.contains("labs.google"));
    }

    #[test]
    fn settings_save_atomic_overwrite_and_load_roundtrip() {
        let dir = temp_dir("save_load");
        let file = dir.join("nested").join("settings.json");

        let mut first = Settings {
            theme: ThemeId::MidnightShield,
            auto_sleep_minutes: 20,
            ..Default::default()
        };
        first.adblock_paused_domains.insert("example.com".to_string());
        first.save(&file).unwrap();
        assert_eq!(Settings::load(&file), first);

        let mut second = first.clone();
        second.theme = ThemeId::SwissMono;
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
    fn settings_load_handles_missing_corrupt_and_partial_json() {
        let dir = temp_dir("fallback");
        let missing = dir.join("missing.json");
        assert_eq!(Settings::load(&missing), Settings::default());

        let corrupt = dir.join("corrupt.json");
        std::fs::write(&corrupt, "{not valid json").unwrap();
        assert_eq!(Settings::load(&corrupt), Settings::default());

        let partial = dir.join("partial.json");
        std::fs::write(&partial, r#"{"auto_sleep_minutes": 30}"#).unwrap();
        let loaded = Settings::load(&partial);
        assert_eq!(loaded.auto_sleep_minutes, 30);
        assert_eq!(loaded.theme, ThemeId::OledCarbon);
        assert_eq!(loaded.workspace_grace_seconds, 45);
        assert!(loaded.adblock_enabled);
        assert!(loaded.never_sleep_domains.contains("labs.google"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
