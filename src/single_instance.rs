use std::io::{Read as _, Write as _};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use url::Url;

pub const COPYDATA_OPEN_URLS_MAGIC: usize = 0x414E_564C; // "ANVL"
pub const COPYDATA_MERGE_TAB_MAGIC: usize = 0x414E_5654; // "ANVT"
pub const MAX_COPYDATA_BYTES: usize = 64 * 1024;
const ALLOWED_LOCAL_EXTENSIONS: &[&str] = &["html", "htm", "pdf"];
const MAX_TRANSFERRED_HISTORY: usize = 100;
const MAX_TRANSFERRED_TITLE_CHARS: usize = 512;
const STALE_DETACH_FILE_AGE_SECS: u64 = 5 * 60;

static DETACH_FILE_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransferredTabPayload {
    pub url: String,
    pub title: String,
    pub pinned: bool,
    pub muted: bool,
    pub zoom_factor: f64,
    pub scroll_y: f64,
    pub history_entries: Vec<String>,
    pub history_index: usize,
    pub screen_x: i32,
    pub screen_y: i32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchArgs {
    pub is_private: bool,
    pub force_new_window: bool,
    pub window_pos: Option<(i32, i32)>,
    pub detach_tab_file: Option<PathBuf>,
    pub open_urls: Vec<String>,
}

fn parse_window_pos_pair(raw: &str) -> Option<(i32, i32)> {
    let (xs, ys) = raw.trim().split_once(',')?;
    let x = xs.trim().parse::<i32>().ok()?;
    let y = ys.trim().parse::<i32>().ok()?;
    Some((x, y))
}

/// Parses process command-line arguments (skipping `argv[0]`) into structured launch flags
/// and sanitized URLs / local document paths.
pub fn parse_launch_args<I, S>(args: I) -> LaunchArgs
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut parsed = LaunchArgs::default();
    let mut after_double_dash = false;
    let mut iter = args.into_iter().skip(1);

    while let Some(raw_arg) = iter.next() {
        let arg = raw_arg.as_ref().trim();
        if arg.is_empty() {
            continue;
        }
        if !after_double_dash {
            if arg == "--" {
                after_double_dash = true;
                continue;
            }
            if arg == "--private" {
                parsed.is_private = true;
                continue;
            }
            if arg == "--new-window" {
                parsed.force_new_window = true;
                continue;
            }
            if arg == "--window-pos" {
                if let Some(val) = iter.next() {
                    if let Some(pos) = parse_window_pos_pair(val.as_ref()) {
                        parsed.window_pos = Some(pos);
                    }
                }
                continue;
            }
            if let Some(rest) = arg.strip_prefix("--window-pos=") {
                if let Some(pos) = parse_window_pos_pair(rest) {
                    parsed.window_pos = Some(pos);
                }
                continue;
            }
            if arg == "--detach-tab-file" {
                if let Some(val) = iter.next() {
                    let p = Path::new(val.as_ref().trim());
                    if is_safe_detach_payload_path(p) {
                        parsed.detach_tab_file = Some(p.to_path_buf());
                    }
                }
                continue;
            }
            if let Some(rest) = arg.strip_prefix("--detach-tab-file=") {
                let p = Path::new(rest.trim());
                if is_safe_detach_payload_path(p) {
                    parsed.detach_tab_file = Some(p.to_path_buf());
                }
                continue;
            }
            if arg.starts_with('-') {
                // Ignore unknown flags safely.
                continue;
            }
        }

        if let Some(safe_url) = sanitize_launch_target(arg) {
            parsed.open_urls.push(safe_url);
        }
    }

    parsed
}

/// Returns `true` if `raw` is a syntactically valid URL with an allowed launch scheme
/// (`http`, `https`, safe non-crash `anvil`, or local `.html`/`.htm`/`.pdf` `file`)
/// and contains no ASCII control characters.
pub fn is_safe_launch_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return false;
    }
    let Ok(url) = Url::parse(trimmed) else {
        return false;
    };
    match url.scheme() {
        "http" | "https" => url.host_str().is_some(),
        "anvil" => crate::config::canonical_internal_url(trimmed)
            .is_some_and(|route| route != crate::config::CRASH_PAGE_URL),
        "file" => {
            let host_ok = url
                .host_str()
                .is_none_or(|h| h.is_empty() || h.eq_ignore_ascii_case("localhost"));
            if !host_ok {
                return false;
            }
            let Ok(path) = url.to_file_path() else {
                return false;
            };
            let path_str = path.to_string_lossy();
            if path_str.starts_with("\\\\") || path_str.starts_with("//") {
                return false;
            }
            path.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ALLOWED_LOCAL_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
        }
        _ => false,
    }
}

fn sanitize_launch_target(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return None;
    }

    // Check explicit URI scheme first so dangerous schemes (`javascript:`, `vbscript:`, `data:`,
    // `ms-msdt:`, etc.) are rejected even before touching the filesystem.
    if let Some(colon) = trimmed.find(':') {
        let prefix = &trimmed[..colon];
        let is_windows_drive = prefix.len() == 1
            && prefix.as_bytes()[0].is_ascii_alphabetic()
            && trimmed
                .as_bytes()
                .get(colon + 1)
                .is_some_and(|b| *b == b'\\' || *b == b'/');
        if !is_windows_drive && is_uri_scheme(prefix) {
            if is_safe_launch_url(trimmed) {
                return Url::parse(trimmed).ok().map(|u| u.to_string());
            }
            return None;
        }
    }

    local_doc_path_to_file_url(Path::new(trimmed))
}

fn is_uri_scheme(prefix: &str) -> bool {
    let mut chars = prefix.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

fn local_doc_path_to_file_url(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !ALLOWED_LOCAL_EXTENSIONS.contains(&ext.as_str()) {
        return None;
    }
    if !path.is_file() {
        return None;
    }
    let abs: PathBuf = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    Url::from_file_path(&abs).ok().map(|u| u.to_string())
}

/// Decodes a `WM_COPYDATA` payload containing JSON-encoded URLs, validating magic bytes,
/// size cap (`<= 64 KiB`), UTF-8 validity, JSON structure, and safe URL schemes.
/// Returns `None` if validation fails or no safe URLs remain.
pub fn decode_copydata_urls(dw_data: usize, bytes: &[u8]) -> Option<Vec<String>> {
    if dw_data != COPYDATA_OPEN_URLS_MAGIC {
        return None;
    }
    if bytes.is_empty() || bytes.len() > MAX_COPYDATA_BYTES {
        return None;
    }
    let json = std::str::from_utf8(bytes).ok()?;
    let urls: Vec<String> = serde_json::from_str(json).ok()?;
    let safe: Vec<String> = urls
        .into_iter()
        .filter(|u| is_safe_launch_url(u))
        .filter_map(|u| Url::parse(u.trim()).ok().map(|parsed| parsed.to_string()))
        .collect();
    (!safe.is_empty()).then_some(safe)
}

fn path_has_dot_segment(raw: &str) -> bool {
    raw.split(['\\', '/']).any(|seg| seg == "." || seg == "..")
}

fn paths_equal_normalized(a: &Path, b: &Path) -> bool {
    if !a.is_absolute() || !b.is_absolute() {
        return false;
    }
    let a_comps: Vec<Component<'_>> = a.components().collect();
    let b_comps: Vec<Component<'_>> = b.components().collect();
    if a_comps.len() != b_comps.len() {
        return false;
    }
    a_comps.iter().zip(b_comps.iter()).all(|(ca, cb)| match (ca, cb) {
        (Component::RootDir, Component::RootDir) => true,
        (Component::Prefix(pa), Component::Prefix(pb)) => pa
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&pb.as_os_str().to_string_lossy()),
        (Component::Normal(sa), Component::Normal(sb)) => {
            #[cfg(windows)]
            {
                sa.to_string_lossy()
                    .eq_ignore_ascii_case(&sb.to_string_lossy())
            }
            #[cfg(not(windows))]
            {
                sa == sb
            }
        }
        _ => false,
    })
}

fn is_valid_detach_file_name(name: &str) -> bool {
    name.starts_with("anvil-detach-")
        && name.ends_with(".json")
        && name.len() > "anvil-detach-.json".len()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn is_safe_detach_payload_path(path: &Path) -> bool {
    let Some(raw) = path.to_str() else {
        return false;
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed != raw || trimmed.chars().any(char::is_control) {
        return false;
    }
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
        return false;
    }
    if !path.is_absolute() || path_has_dot_segment(trimmed) {
        return false;
    }
    if path
        .components()
        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return false;
    }
    let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if !is_valid_detach_file_name(file_name) {
        return false;
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    paths_equal_normalized(parent, &std::env::temp_dir())
}

fn normalize_safe_transfer_url(raw: &str) -> Option<String> {
    if !is_safe_launch_url(raw) {
        return None;
    }
    let trimmed = raw.trim();
    if let Some(route) = crate::config::canonical_internal_url(trimmed) {
        return Some(route.to_string());
    }
    Url::parse(trimmed).ok().map(|u| u.to_string())
}

fn sanitize_transferred_tab(mut payload: TransferredTabPayload) -> Option<TransferredTabPayload> {
    let normalized_url = normalize_safe_transfer_url(&payload.url)?;
    payload.url = normalized_url.clone();

    let mut sanitized_history: Vec<String> = Vec::new();
    let mut adjusted_index: usize = 0;
    let orig_idx = payload.history_index;
    for (idx, entry) in payload.history_entries.into_iter().enumerate() {
        if let Some(norm) = normalize_safe_transfer_url(&entry) {
            if idx <= orig_idx {
                adjusted_index = sanitized_history.len();
            }
            sanitized_history.push(norm);
        }
    }
    if sanitized_history.len() > MAX_TRANSFERRED_HISTORY {
        let excess = sanitized_history.len() - MAX_TRANSFERRED_HISTORY;
        sanitized_history.drain(0..excess);
        adjusted_index = adjusted_index.saturating_sub(excess);
    }
    if sanitized_history.is_empty() {
        sanitized_history.push(normalized_url);
        adjusted_index = 0;
    } else {
        adjusted_index = adjusted_index.min(sanitized_history.len() - 1);
    }
    payload.history_entries = sanitized_history;
    payload.history_index = adjusted_index;

    payload.zoom_factor = if payload.zoom_factor.is_finite() {
        payload.zoom_factor.clamp(0.25, 5.0)
    } else {
        1.0
    };
    payload.scroll_y = if payload.scroll_y.is_finite() {
        payload.scroll_y.clamp(0.0, 1_000_000.0)
    } else {
        0.0
    };
    payload.title = payload
        .title
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_TRANSFERRED_TITLE_CHARS)
        .collect();

    Some(payload)
}

/// Validates, sanitizes, and serializes a [`TransferredTabPayload`] into a bounded JSON byte
/// buffer (`<= MAX_COPYDATA_BYTES`) suitable for cross-process `WM_COPYDATA` or temp-file handoff.
/// When the serialized payload exceeds `MAX_COPYDATA_BYTES`, progressively trims the history entry
/// farthest from `history_index` down to `[url]` at index `0`.
pub fn encode_transferred_tab(payload: &TransferredTabPayload) -> Option<Vec<u8>> {
    let mut sanitized = sanitize_transferred_tab(payload.clone())?;
    loop {
        let bytes = serde_json::to_vec(&sanitized).ok()?;
        if bytes.is_empty() {
            return None;
        }
        if bytes.len() <= MAX_COPYDATA_BYTES {
            return Some(bytes);
        }
        let len = sanitized.history_entries.len();
        if len <= 1 {
            if len == 1 && sanitized.history_entries[0] != sanitized.url {
                sanitized.history_entries[0] = sanitized.url.clone();
                sanitized.history_index = 0;
                continue;
            }
            return None;
        }
        let idx = sanitized.history_index.min(len - 1);
        let dist_front = idx;
        let dist_back = (len - 1).saturating_sub(idx);
        if dist_front >= dist_back && idx > 0 {
            sanitized.history_entries.remove(0);
            sanitized.history_index = idx - 1;
        } else if idx < len - 1 {
            sanitized.history_entries.pop();
        } else {
            sanitized.history_entries = vec![sanitized.url.clone()];
            sanitized.history_index = 0;
        }
    }
}

/// Decodes and strictly validates a `WM_COPYDATA` [`TransferredTabPayload`], checking magic bytes,
/// size bounds (`<= 64 KiB`), UTF-8/JSON validity, safe URL schemes, history sanitization, and
/// numeric clamping.
pub fn decode_transferred_tab(dw_data: usize, bytes: &[u8]) -> Option<TransferredTabPayload> {
    if dw_data != COPYDATA_MERGE_TAB_MAGIC {
        return None;
    }
    if bytes.is_empty() || bytes.len() > MAX_COPYDATA_BYTES {
        return None;
    }
    let json = std::str::from_utf8(bytes).ok()?;
    let payload: TransferredTabPayload = serde_json::from_str(json).ok()?;
    sanitize_transferred_tab(payload)
}

/// Writes a validated [`TransferredTabPayload`] into a unique temp file
/// (`anvil-detach-{pid}-{seq}.json`) using `create_new` so symlinks are never followed.
pub fn write_detach_tab_payload_file(payload: &TransferredTabPayload) -> Option<PathBuf> {
    let bytes = encode_transferred_tab(payload)?;
    let temp_dir = std::env::temp_dir();
    let pid = std::process::id();
    for _ in 0..8 {
        let seq = DETACH_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = temp_dir.join(format!("anvil-detach-{pid}-{seq}.json"));
        if !is_safe_detach_payload_path(&path) {
            return None;
        }
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                if file.write_all(&bytes).is_ok() {
                    return Some(path);
                }
                drop(file);
                let _ = std::fs::remove_file(&path);
                return None;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
    }
    None
}

/// Reads, validates, and deletes a detached-tab payload file inside `std::env::temp_dir()`.
/// Strictly rejects paths outside `temp_dir`, filenames not matching `anvil-detach-*.json`
/// (including NTFS Alternate Data Streams), directory junctions/symlinks, and payloads exceeding
/// `MAX_COPYDATA_BYTES`. Only deletes the file after payload validation succeeds.
pub fn consume_detach_tab_payload_file(path: &Path) -> Option<TransferredTabPayload> {
    if !is_safe_detach_payload_path(path) {
        return None;
    }
    let file_name = path.file_name()?.to_str()?;
    let parent = path.parent()?;
    let canon_temp_dir = std::fs::canonicalize(std::env::temp_dir()).ok()?;
    let canon_parent = std::fs::canonicalize(parent).ok()?;
    if canon_parent != canon_temp_dir {
        return None;
    }
    let safe_path = canon_temp_dir.join(file_name);
    let meta = std::fs::symlink_metadata(&safe_path).ok()?;
    if !meta.file_type().is_file() || meta.len() > MAX_COPYDATA_BYTES as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    let file = std::fs::File::open(&safe_path).ok()?;
    file.take((MAX_COPYDATA_BYTES as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > MAX_COPYDATA_BYTES {
        return None;
    }
    let payload = decode_transferred_tab(COPYDATA_MERGE_TAB_MAGIC, &bytes)?;
    let _ = std::fs::remove_file(&safe_path);
    Some(payload)
}

/// Best-effort sweep of stale `anvil-detach-*.json` temp files older than 5 minutes.
pub fn sweep_stale_detach_tab_files() {
    let temp_dir = std::env::temp_dir();
    let Ok(entries) = std::fs::read_dir(temp_dir) else {
        return;
    };
    let now = std::time::SystemTime::now();
    let max_age = std::time::Duration::from_secs(STALE_DETACH_FILE_AGE_SECS);
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if !name_str.starts_with("anvil-detach-") || !name_str.ends_with(".json") {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.file_type().is_file() {
            continue;
        }
        if let Ok(modified) = meta.modified() {
            if now.duration_since(modified).is_ok_and(|age| age >= max_age) {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
}

#[cfg(windows)]
mod win_ipc {
    use std::ffi::c_void;
    use std::thread;
    use std::time::Duration;

    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, LPARAM, WPARAM,
    };
    use windows::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, IsIconic, SendMessageTimeoutW, SetForegroundWindow, ShowWindow,
        SMTO_ABORTIFHUNG, SW_RESTORE, WM_COPYDATA,
    };
    use windows_core::{w, HSTRING};

    use super::{LaunchArgs, COPYDATA_OPEN_URLS_MAGIC, MAX_COPYDATA_BYTES};

    const APP_USER_MODEL_ID: windows_core::PCWSTR = w!("AnvilForge.AnvilBrowser");
    const INSTANCE_MUTEX_NAME: windows_core::PCWSTR = w!("Local\\AnvilBrowser_SingleInstance_v1");
    const RUNNING_MUTEX_NAME: windows_core::PCWSTR = w!("Local\\AnvilBrowser_Running_v1");

    pub struct SingleInstanceGuard(HANDLE);

    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    /// Process-lifetime shared mutex held by EVERY running AnvilBrowser process
    /// (primary, `--private`, and `--new-window`) so Inno Setup `AppMutex` detects
    /// all live browser windows before upgrading or uninstalling.
    pub struct RunningProcessMutex(HANDLE);

    impl Drop for RunningProcessMutex {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    /// Acquires the shared running-process mutex (`Local\AnvilBrowser_Running_v1`).
    /// Safe to call in every browser process; multiple processes share the handle until exit.
    pub fn acquire_running_mutex() -> Option<RunningProcessMutex> {
        let handle = unsafe { CreateMutexW(None, false, RUNNING_MUTEX_NAME) }.ok()?;
        if handle.is_invalid() {
            None
        } else {
            Some(RunningProcessMutex(handle))
        }
    }

    pub enum InstanceAcquisition {
        Primary(SingleInstanceGuard),
        ForwardedToExisting,
        IndependentWindow,
    }

    /// Registers AnvilBrowser's explicit AppUserModelID for Windows taskbar grouping and jump lists.
    pub fn set_app_user_model_id() {
        unsafe {
            let _ = SetCurrentProcessExplicitAppUserModelID(APP_USER_MODEL_ID);
        }
    }

    /// Attempts to acquire the per-user single-instance mutex. Private and explicit `--new-window`
    /// launches always spawn an independent window. When an existing instance owns the mutex,
    /// restores/foregrounds its window and forwards `args.open_urls` via `WM_COPYDATA`.
    pub fn try_acquire_or_forward(
        args: &LaunchArgs,
        main_class_name: &str,
    ) -> Result<InstanceAcquisition, String> {
        if args.is_private || args.force_new_window || args.detach_tab_file.is_some() {
            return Ok(InstanceAcquisition::IndependentWindow);
        }

        let handle = unsafe { CreateMutexW(None, false, INSTANCE_MUTEX_NAME) }
            .map_err(|err| format!("CreateMutexW failed: {err}"))?;
        let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;

        if !already_exists {
            return Ok(InstanceAcquisition::Primary(SingleInstanceGuard(handle)));
        }

        let class_wide = HSTRING::from(main_class_name);
        let mut existing = None;
        for attempt in 0..5 {
            if let Ok(hwnd) = unsafe { FindWindowW(&class_wide, None) } {
                if !hwnd.0.is_null() {
                    existing = Some(hwnd);
                    break;
                }
            }
            if attempt < 4 {
                thread::sleep(Duration::from_millis(100));
            }
        }

        let Some(hwnd) = existing else {
            // Existing mutex holder has no visible top-level window (e.g., exiting or crashed);
            // keep the handle and become primary so the user is never left with a silent exit.
            return Ok(InstanceAcquisition::Primary(SingleInstanceGuard(handle)));
        };

        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }

        if !args.open_urls.is_empty() {
            if let Ok(payload) = serde_json::to_vec(&args.open_urls) {
                if !payload.is_empty() && payload.len() <= MAX_COPYDATA_BYTES {
                    let cds = COPYDATASTRUCT {
                        dwData: COPYDATA_OPEN_URLS_MAGIC,
                        cbData: payload.len() as u32,
                        lpData: payload.as_ptr() as *mut c_void,
                    };
                    let mut result = 0usize;
                    unsafe {
                        let _ = SendMessageTimeoutW(
                            hwnd,
                            WM_COPYDATA,
                            WPARAM(0),
                            LPARAM(&cds as *const COPYDATASTRUCT as isize),
                            SMTO_ABORTIFHUNG,
                            3000,
                            Some(&mut result),
                        );
                    }
                }
            }
        }

        unsafe {
            let _ = CloseHandle(handle);
        }
        Ok(InstanceAcquisition::ForwardedToExisting)
    }
}

#[cfg(windows)]
pub use win_ipc::{
    acquire_running_mutex, set_app_user_model_id, try_acquire_or_forward, InstanceAcquisition,
    RunningProcessMutex, SingleInstanceGuard,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "anvil_single_instance_{label}_{}_{nanos}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn parse_launch_args_handles_flags_safe_urls_and_rejects_dangerous_schemes() {
        let parsed = parse_launch_args([
            "anvil-browser.exe",
            "--private",
            "--new-window",
            "--unknown-flag",
            "https://example.com/path?a=1",
            "http://localhost:8080/",
            "anvil://home",
            "javascript:alert(1)",
            "vbscript:msgbox(1)",
            "data:text/html,<script>alert(1)</script>",
            "ms-msdt:/id PCWDiagnostic",
            "JAVASCRIPT:void(0)",
            "ftp://example.com/file",
            "not-a-valid-path-or-url",
        ]);

        assert!(parsed.is_private);
        assert!(parsed.force_new_window);
        assert_eq!(
            parsed.open_urls,
            vec![
                "https://example.com/path?a=1".to_string(),
                "http://localhost:8080/".to_string(),
                "anvil://home".to_string(),
            ]
        );
    }

    #[test]
    fn parse_launch_args_converts_existing_local_docs_to_file_urls() {
        let dir = unique_temp_dir("docs");
        let html_path = dir.join("sample.html");
        let htm_path = dir.join("legacy.HTM");
        let pdf_path = dir.join("manual.pdf");
        let exe_path = dir.join("payload.exe");
        let missing_html = dir.join("missing.html");

        fs::write(&html_path, "<h1>hi</h1>").expect("write html");
        fs::write(&htm_path, "<h1>hi</h1>").expect("write htm");
        fs::write(&pdf_path, "%PDF-1.4").expect("write pdf");
        fs::write(&exe_path, "MZ").expect("write exe");

        let parsed = parse_launch_args([
            "anvil-browser.exe",
            html_path.to_str().unwrap(),
            htm_path.to_str().unwrap(),
            pdf_path.to_str().unwrap(),
            exe_path.to_str().unwrap(),
            missing_html.to_str().unwrap(),
        ]);

        assert!(!parsed.is_private);
        assert!(!parsed.force_new_window);
        assert_eq!(parsed.open_urls.len(), 3);
        for url in &parsed.open_urls {
            assert!(url.starts_with("file:///"), "expected file:/// URL, got {url}");
        }
        assert!(parsed.open_urls[0].ends_with("/sample.html"));
        assert!(parsed.open_urls[1].to_ascii_lowercase().ends_with("/legacy.htm"));
        assert!(parsed.open_urls[2].ends_with("/manual.pdf"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn decode_copydata_urls_validates_magic_utf8_size_json_and_schemes() {
        let valid_json = serde_json::to_vec(&vec![
            "https://example.com",
            "anvil://home",
            "anvil://crash",
            "anvil://unknown",
            "file://evil-server/share/doc.pdf",
            "file:///C:/Windows/System32/cmd.exe",
            "javascript:alert(1)",
            "data:text/html,hi",
            "ms-msdt:/id foo",
            "file:///C:/docs/guide.pdf",
        ])
        .unwrap();

        assert_eq!(
            decode_copydata_urls(COPYDATA_OPEN_URLS_MAGIC, &valid_json),
            Some(vec![
                "https://example.com/".to_string(),
                "anvil://home".to_string(),
                "file:///C:/docs/guide.pdf".to_string(),
            ])
        );

        assert!(!is_safe_launch_url("anvil://crash"));
        assert!(!is_safe_launch_url("anvil://settings-evil"));
        assert!(is_safe_launch_url("anvil://settings#gorunum"));
        assert!(!is_safe_launch_url("file://smbserver/share/a.html"));
        assert!(!is_safe_launch_url("file:///C:/tools/app.exe"));
        assert!(is_safe_launch_url("file:///C:/docs/page.htm"));

        // Wrong magic rejected.
        assert_eq!(decode_copydata_urls(0xDEAD_BEEF, &valid_json), None);
        // Empty payload rejected.
        assert_eq!(decode_copydata_urls(COPYDATA_OPEN_URLS_MAGIC, &[]), None);
        // Invalid UTF-8 rejected.
        assert_eq!(
            decode_copydata_urls(COPYDATA_OPEN_URLS_MAGIC, &[0xFF, 0xFE, 0xFD]),
            None
        );
        // Invalid JSON rejected.
        assert_eq!(
            decode_copydata_urls(COPYDATA_OPEN_URLS_MAGIC, b"{not-json"),
            None
        );
        // Only dangerous schemes rejected.
        assert_eq!(
            decode_copydata_urls(
                COPYDATA_OPEN_URLS_MAGIC,
                br#"["javascript:alert(1)","vbscript:x","data:text/plain,hi"]"#
            ),
            None
        );
        // Oversized payload (> 64 KiB) rejected.
        let mut oversized = Vec::with_capacity(MAX_COPYDATA_BYTES + 16);
        oversized.extend_from_slice(br#"["https://example.com/"#);
        oversized.resize(MAX_COPYDATA_BYTES + 1, b'a');
        assert_eq!(
            decode_copydata_urls(COPYDATA_OPEN_URLS_MAGIC, &oversized),
            None
        );
    }

    #[test]
    fn parse_launch_args_handles_window_pos_and_detached_urls() {
        // Positive coordinates + detached https URL after `--`.
        let parsed = parse_launch_args([
            "anvil-browser.exe",
            "--new-window",
            "--window-pos",
            "420,180",
            "--",
            "https://example.com/tab",
        ]);
        assert!(!parsed.is_private);
        assert!(parsed.force_new_window);
        assert_eq!(parsed.window_pos, Some((420, 180)));
        assert_eq!(parsed.open_urls, vec!["https://example.com/tab".to_string()]);

        // Negative multi-monitor coordinates (left/top monitor) + private mode + anvil:// routes.
        let neg = parse_launch_args([
            "anvil-browser.exe",
            "--private",
            "--window-pos",
            "-1440,-120",
            "--",
            "anvil://home",
            "anvil://settings",
            "anvil://history",
            "anvil://downloads",
            "anvil://passwords",
            "http://localhost:3000/app",
        ]);
        assert!(neg.is_private);
        assert_eq!(neg.window_pos, Some((-1440, -120)));
        assert_eq!(
            neg.open_urls,
            vec![
                "anvil://home".to_string(),
                "anvil://settings".to_string(),
                "anvil://history".to_string(),
                "anvil://downloads".to_string(),
                "anvil://passwords".to_string(),
                "http://localhost:3000/app".to_string(),
            ]
        );

        // Equals syntax works too.
        let eq_pos = parse_launch_args([
            "anvil-browser.exe",
            "--new-window",
            "--window-pos=-320,90",
            "--",
            "https://rust-lang.org/",
        ]);
        assert_eq!(eq_pos.window_pos, Some((-320, 90)));
        assert_eq!(eq_pos.open_urls, vec!["https://rust-lang.org/".to_string()]);

        // Malformed --window-pos values are ignored cleanly without crashing.
        for bad in [
            vec!["anvil-browser.exe", "--window-pos"],
            vec!["anvil-browser.exe", "--window-pos", "abc,120"],
            vec!["anvil-browser.exe", "--window-pos", "420"],
            vec!["anvil-browser.exe", "--window-pos", "1,2,3"],
            vec!["anvil-browser.exe", "--window-pos=not-a-pair"],
            vec!["anvil-browser.exe", "--window-pos", "9999999999999,10"],
        ] {
            let p = parse_launch_args(bad);
            assert_eq!(p.window_pos, None);
        }
    }

    #[test]
    fn transferred_tab_payload_roundtrip_validation_and_sanitization() {
        let payload = TransferredTabPayload {
            url: "https://example.com/article?id=42".to_string(),
            title: "  Merhaba Dünya — AnvilBrowser  ".to_string(),
            pinned: true,
            muted: true,
            zoom_factor: 1.5,
            scroll_y: 420.5,
            history_entries: vec![
                "https://example.com/".to_string(),
                "https://example.com/article?id=42".to_string(),
                "https://example.com/next".to_string(),
            ],
            history_index: 1,
            screen_x: 640,
            screen_y: 48,
        };
        let encoded = encode_transferred_tab(&payload).expect("encode valid payload");
        let decoded =
            decode_transferred_tab(COPYDATA_MERGE_TAB_MAGIC, &encoded).expect("decode valid");
        assert_eq!(decoded.url, "https://example.com/article?id=42");
        assert_eq!(decoded.title, "Merhaba Dünya — AnvilBrowser");
        assert!(decoded.pinned);
        assert!(decoded.muted);
        assert!((decoded.zoom_factor - 1.5).abs() < f64::EPSILON);
        assert!((decoded.scroll_y - 420.5).abs() < f64::EPSILON);
        assert_eq!(decoded.history_entries.len(), 3);
        assert_eq!(decoded.history_index, 1);
        assert_eq!(decoded.screen_x, 640);
        assert_eq!(decoded.screen_y, 48);

        // Wrong magic / empty / oversized rejected.
        assert_eq!(decode_transferred_tab(COPYDATA_OPEN_URLS_MAGIC, &encoded), None);
        assert_eq!(decode_transferred_tab(COPYDATA_MERGE_TAB_MAGIC, &[]), None);
        let oversized = vec![b' '; MAX_COPYDATA_BYTES + 1];
        assert_eq!(
            decode_transferred_tab(COPYDATA_MERGE_TAB_MAGIC, &oversized),
            None
        );

        // Dangerous URLs rejected on both encode and decode.
        for bad_url in [
            "javascript:alert(1)",
            "data:text/html,<script>x</script>",
            "file://smb-host/share/doc.html",
            "anvil://crash",
            "https://example.com/\nheader",
            "file:///C:/Windows/System32/cmd.exe",
        ] {
            let mut bad = payload.clone();
            bad.url = bad_url.to_string();
            assert_eq!(encode_transferred_tab(&bad), None, "must reject {bad_url}");
            let raw_json = serde_json::to_vec(&bad).unwrap();
            assert_eq!(
                decode_transferred_tab(COPYDATA_MERGE_TAB_MAGIC, &raw_json),
                None,
                "decode must reject {bad_url}"
            );
        }

        // History sanitization filters unsafe entries, caps at 100, defaults empty -> [url],
        // clamps zoom/scroll, handles non-finite floats, and caps title to 512 chars.
        let mut dirty_history: Vec<String> = (0..120)
            .map(|i| format!("https://example.com/page/{i}"))
            .collect();
        dirty_history.insert(0, "javascript:evil()".to_string());
        dirty_history.insert(5, "anvil://crash".to_string());
        let dirty_raw = serde_json::json!({
            "url": "https://example.com/final",
            "title": format!("  {}  \t\n", "A".repeat(600)),
            "pinned": false,
            "muted": false,
            "zoom_factor": 99.0,
            "scroll_y": -50.0,
            "history_entries": dirty_history,
            "history_index": 999,
            "screen_x": 0,
            "screen_y": 0,
        });
        let dirty_bytes = serde_json::to_vec(&dirty_raw).unwrap();
        let cleaned = decode_transferred_tab(COPYDATA_MERGE_TAB_MAGIC, &dirty_bytes).unwrap();
        assert_eq!(cleaned.history_entries.len(), 100);
        assert_eq!(cleaned.history_index, 99);
        assert!(cleaned
            .history_entries
            .iter()
            .all(|u| !u.starts_with("javascript:") && u != "anvil://crash"));
        assert!((cleaned.zoom_factor - 5.0).abs() < f64::EPSILON);
        assert!((cleaned.scroll_y - 0.0).abs() < f64::EPSILON);
        assert_eq!(cleaned.title.chars().count(), 512);

        // Empty history after filtering defaults to [url] with index 0, and non-finite floats reset.
        let mut non_finite = payload.clone();
        non_finite.zoom_factor = f64::NAN;
        non_finite.scroll_y = f64::INFINITY;
        non_finite.history_entries = vec!["javascript:void(0)".to_string()];
        non_finite.history_index = 4;
        let nf_encoded = encode_transferred_tab(&non_finite).unwrap();
        let nf_decoded = decode_transferred_tab(COPYDATA_MERGE_TAB_MAGIC, &nf_encoded).unwrap();
        assert_eq!(nf_decoded.history_entries, vec![non_finite.url]);
        assert_eq!(nf_decoded.history_index, 0);
        assert!((nf_decoded.zoom_factor - 1.0).abs() < f64::EPSILON);
        assert!((nf_decoded.scroll_y - 0.0).abs() < f64::EPSILON);
    }

    #[test]
    fn encode_transferred_tab_trims_oversized_history_preserving_current_and_nearby() {
        // 80 URLs each ~1100 bytes => > 88 KiB raw (> 64 KiB MAX_COPYDATA_BYTES).
        let long_pad = "x".repeat(1050);
        let history_entries: Vec<String> = (0..80)
            .map(|i| format!("https://example.com/page/{i:03}?pad={long_pad}"))
            .collect();
        let current_idx = 45;
        let current_url = history_entries[current_idx].clone();
        let payload = TransferredTabPayload {
            url: current_url.clone(),
            title: "Long History Tab".to_string(),
            pinned: false,
            muted: false,
            zoom_factor: 1.0,
            scroll_y: 120.0,
            history_entries: history_entries.clone(),
            history_index: current_idx,
            screen_x: 100,
            screen_y: 200,
        };
        let raw_len = serde_json::to_vec(&payload).unwrap().len();
        assert!(
            raw_len > MAX_COPYDATA_BYTES,
            "precondition: raw payload ({raw_len}) must exceed MAX_COPYDATA_BYTES"
        );

        let encoded = encode_transferred_tab(&payload).expect("must trim oversized history");
        assert!(encoded.len() <= MAX_COPYDATA_BYTES);
        let decoded = decode_transferred_tab(COPYDATA_MERGE_TAB_MAGIC, &encoded)
            .expect("trimmed payload must decode");
        assert_eq!(decoded.url, current_url);
        assert_eq!(decoded.history_entries[decoded.history_index], current_url);
        assert!(decoded.history_entries.len() < 80);
        assert!(
            decoded.history_entries.len() >= 10,
            "should preserve substantial nearby history, got {}",
            decoded.history_entries.len()
        );
        // Immediate back & forward neighbors around index 45 must survive trimming.
        assert_eq!(
            decoded.history_entries[decoded.history_index - 1],
            history_entries[current_idx - 1]
        );
        assert_eq!(
            decoded.history_entries[decoded.history_index + 1],
            history_entries[current_idx + 1]
        );

        // Even a 1-entry payload exceeding MAX_COPYDATA_BYTES still returns None.
        let huge_url = format!("https://example.com/?q={}", "a".repeat(MAX_COPYDATA_BYTES));
        let impossible = TransferredTabPayload {
            url: huge_url.clone(),
            title: "Huge".to_string(),
            pinned: false,
            muted: false,
            zoom_factor: 1.0,
            scroll_y: 0.0,
            history_entries: vec![huge_url],
            history_index: 0,
            screen_x: 0,
            screen_y: 0,
        };
        assert_eq!(encode_transferred_tab(&impossible), None);
    }

    #[test]
    fn detach_tab_payload_file_write_consume_deletes_and_rejects_unsafe_paths() {
        let payload = TransferredTabPayload {
            url: "https://rust-lang.org/learn".to_string(),
            title: "Learn Rust".to_string(),
            pinned: false,
            muted: true,
            zoom_factor: 1.25,
            scroll_y: 880.0,
            history_entries: vec![
                "https://rust-lang.org/".to_string(),
                "https://rust-lang.org/learn".to_string(),
            ],
            history_index: 1,
            screen_x: 100,
            screen_y: 200,
        };
        let path = write_detach_tab_payload_file(&payload).expect("write detach temp file");
        assert!(path.is_file());
        let consumed = consume_detach_tab_payload_file(&path).expect("consume detach temp file");
        assert_eq!(consumed, payload);
        assert!(
            !path.exists(),
            "detach payload temp file must be deleted after valid consume"
        );
        // Second consume returns None cleanly.
        assert_eq!(consume_detach_tab_payload_file(&path), None);

        // ParentDir traversal, relative, ADS, and UNC paths are rejected.
        assert_eq!(
            consume_detach_tab_payload_file(Path::new(r"C:\Temp\..\anvil-detach-1-1.json")),
            None
        );
        assert_eq!(
            consume_detach_tab_payload_file(Path::new(r"\\evil-server\share\anvil-detach-1-1.json")),
            None
        );
        assert_eq!(
            consume_detach_tab_payload_file(Path::new("anvil-detach-1-1.json")),
            None
        );
        let ads_path = std::env::temp_dir().join("anvil-detach-1-1.json:evil");
        assert!(!is_safe_detach_payload_path(&ads_path));
        assert_eq!(consume_detach_tab_payload_file(&ads_path), None);

        // A file outside std::env::temp_dir() (even with matching filename) is rejected AND remains intact.
        let dir = unique_temp_dir("outside_detach");
        let outside = dir.join("anvil-detach-outside.json");
        let valid_bytes = encode_transferred_tab(&payload).unwrap();
        fs::write(&outside, &valid_bytes).unwrap();
        assert_eq!(consume_detach_tab_payload_file(&outside), None);
        assert!(
            outside.exists(),
            "file outside temp_dir must NEVER be deleted"
        );
        let _ = fs::remove_dir_all(&dir);

        // A file directly inside temp_dir WITHOUT `anvil-detach-*.json` name is rejected AND remains intact.
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let wrong_name = std::env::temp_dir().join(format!(
            "anvil_other_file_{}_{nanos}.json",
            std::process::id()
        ));
        fs::write(&wrong_name, &valid_bytes).unwrap();
        assert_eq!(consume_detach_tab_payload_file(&wrong_name), None);
        assert!(
            wrong_name.exists(),
            "file in temp_dir without anvil-detach-*.json name must NEVER be deleted"
        );
        let _ = fs::remove_file(&wrong_name);

        // Corrupt `anvil-detach-*.json` inside temp_dir fails validation and is not blindly deleted.
        let corrupt = std::env::temp_dir().join(format!(
            "anvil-detach-corrupt-{}-{nanos}.json",
            std::process::id()
        ));
        fs::write(&corrupt, b"{not valid json").unwrap();
        assert_eq!(consume_detach_tab_payload_file(&corrupt), None);
        assert!(
            corrupt.exists(),
            "non-payload file must remain intact if decode fails"
        );
        let _ = fs::remove_file(&corrupt);
    }

    #[test]
    fn parse_launch_args_handles_detach_tab_file_flag_and_rejects_traversal() {
        let valid1 = std::env::temp_dir().join("anvil-detach-1-1.json");
        let valid1_str = valid1.to_str().unwrap();
        let p1 = parse_launch_args([
            "anvil-browser.exe",
            "--new-window",
            "--detach-tab-file",
            valid1_str,
            "--",
            "https://example.com/",
        ]);
        assert_eq!(p1.detach_tab_file, Some(valid1));

        let valid2 = std::env::temp_dir().join("anvil-detach-2-3.json");
        let eq_arg = format!("--detach-tab-file={}", valid2.to_str().unwrap());
        let p2 = parse_launch_args(["anvil-browser.exe", "--private", eq_arg.as_str()]);
        assert!(p2.is_private);
        assert_eq!(p2.detach_tab_file, Some(valid2));

        // Traversal, UNC, outside temp_dir, wrong filename, relative, and ADS paths are rejected.
        let outside_subdir = std::env::temp_dir()
            .join("subdir")
            .join("anvil-detach-1-1.json");
        let wrong_name = std::env::temp_dir().join("secret.json");
        let ads_name = std::env::temp_dir().join("anvil-detach-1-1.json:stream");
        for bad in [
            r"C:\Temp\..\secret.json",
            r"\\attacker\share\anvil-detach-1-1.json",
            "anvil-detach-1-1.json",
            outside_subdir.to_str().unwrap(),
            wrong_name.to_str().unwrap(),
            ads_name.to_str().unwrap(),
        ] {
            let parsed = parse_launch_args(["anvil-browser.exe", "--detach-tab-file", bad]);
            assert_eq!(
                parsed.detach_tab_file, None,
                "must reject unsafe detach path: {bad}"
            );
        }
    }
}
