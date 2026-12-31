use std::path::{Path, PathBuf};

use url::Url;

pub const COPYDATA_OPEN_URLS_MAGIC: usize = 0x414E_564C; // "ANVL"
pub const MAX_COPYDATA_BYTES: usize = 64 * 1024;
const ALLOWED_LOCAL_EXTENSIONS: &[&str] = &["html", "htm", "pdf"];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchArgs {
    pub is_private: bool,
    pub force_new_window: bool,
    pub window_pos: Option<(i32, i32)>,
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
        if args.is_private || args.force_new_window {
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
}
