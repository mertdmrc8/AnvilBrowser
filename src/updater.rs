//! GitHub Releases tabanlı, API kota sınırsız (`403` içermeyen) Windows otomatik güncelleme modülü.
//!
//! `api.github.com` yerine doğrudan `https://github.com/{owner}/{repo}/releases/latest`
//! yönlendirmesini okuyarak en son sürümü tespit eder.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ureq::ResponseExt;

pub const GITHUB_OWNER: &str = "mertdmrc8";
pub const GITHUB_REPO: &str = "AnvilBrowser";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const MIN_VALID_PE_BYTES: u64 = 100 * 1024; // > 100 KB
const MAX_DOWNLOAD_BYTES: u64 = 256 * 1024 * 1024; // 256 MiB üst sınırı
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const CHUNK_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub tag_name: String,
    pub html_url: String,
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
    pub is_setup_installer: bool,
}

#[derive(Debug)]
pub enum UpdateEvent {
    UpToDate,
    Available(ReleaseInfo),
    Error(String),
    /// Kurulum sihirbazı UAC ile başlatıldı — uygulama kapanıp güncellemeye izin vermeli.
    InstallerLaunched,
    /// Taşınabilir `.exe` güncellendi — yeni binary yeniden başlatılabilir.
    DownloadFinished(PathBuf),
    DownloadError(String),
}

/// Opsiyonel baştaki `v`/`V` önekini temizleyip yalnızca `major.minor.patch` biçimini ayrıştırır.
/// Ön-sürüm (`-beta`), derleme eki (`+1`) veya geçersiz girdileri reddeder.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim();
    let core = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let mut parts = core.split('.');
    let major = parse_strict_u64(parts.next()?)?;
    let minor = parse_strict_u64(parts.next()?)?;
    let patch = parse_strict_u64(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn parse_strict_u64(segment: &str) -> Option<u64> {
    if segment.is_empty() || !segment.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    segment.parse::<u64>().ok()
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

fn parse_https_host_and_path(url: &str) -> Option<(String, &str)> {
    let u = url.trim();
    if u.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let rest = u.strip_prefix("https://")?;
    let slash_idx = rest.find('/')?;
    let authority = &rest[..slash_idx];
    let path_and_query = &rest[slash_idx..];
    if authority.is_empty()
        || authority.contains('@')
        || authority.contains('\\')
        || authority.contains('?')
        || authority.contains('#')
        || authority.contains(':')
    {
        return None;
    }
    let path_only = path_and_query.split(['?', '#']).next().unwrap_or("");
    if path_only.contains('\\') || path_only.contains("..") {
        return None;
    }
    let lower_path = path_only.to_ascii_lowercase();
    if lower_path.contains("%2e") || lower_path.contains("%2f") || lower_path.contains("%5c") {
        return None;
    }
    Some((authority.to_ascii_lowercase(), path_only))
}

/// İndirme adresinin yalnızca güvenilir HTTPS GitHub Releases kaynaklarına işaret ettiğini doğrular.
pub fn is_trusted_download_url(url: &str) -> bool {
    let Some((host, path)) = parse_https_host_and_path(url) else {
        return false;
    };
    match host.as_str() {
        "github.com" => {
            let expected_path = format!("/{GITHUB_OWNER}/{GITHUB_REPO}/releases/download/");
            path.starts_with(&expected_path) && path.len() > expected_path.len()
        }
        "objects.githubusercontent.com"
        | "release-assets.githubusercontent.com"
        | "github-releases.githubusercontent.com" => path.len() > 1,
        _ => false,
    }
}

/// Akışı 64 KB parçalar halinde `dst_path` dosyasına yazar; PE `MZ` başlığını, `> 100 KB`
/// alt sınırını, `<= 256 MiB` üst sınırını ve varsa `Content-Length` tam eşitliğini doğrular.
/// Herhangi bir hatada `dst_path` dosyasını siler.
pub fn stream_and_verify_pe(
    reader: impl Read,
    dst_path: &Path,
    expected_len: Option<u64>,
) -> Result<u64, String> {
    if let Some(exp) = expected_len {
        if exp <= MIN_VALID_PE_BYTES {
            return Err(format!(
                "Sunucu beklenenden küçük dosya bildirdi ({exp} bayt); indirme reddedildi."
            ));
        }
        if exp > MAX_DOWNLOAD_BYTES {
            return Err(format!(
                "Güncelleme dosyası 256 MB güvenlik sınırını aşıyor ({exp} bayt)."
            ));
        }
    }

    let mut out_file = std::fs::File::create(dst_path)
        .map_err(|e| format!("Geçici güncelleme dosyası oluşturulamadı: {e}"))?;
    let mut limited = reader.take(MAX_DOWNLOAD_BYTES + 1);
    let mut buf = vec![0u8; CHUNK_BYTES];
    let mut total_written: u64 = 0;
    let mut magic = [0u8; 2];
    let mut magic_len = 0usize;

    loop {
        match limited.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                total_written += n as u64;
                if total_written > MAX_DOWNLOAD_BYTES {
                    drop(out_file);
                    let _ = std::fs::remove_file(dst_path);
                    return Err(
                        "İndirme 256 MB güvenlik sınırını aştığı için iptal edildi.".to_string(),
                    );
                }
                if magic_len < 2 {
                    let take = (2 - magic_len).min(n);
                    magic[magic_len..magic_len + take].copy_from_slice(&buf[..take]);
                    magic_len += take;
                }
                if let Err(e) = out_file.write_all(&buf[..n]) {
                    drop(out_file);
                    let _ = std::fs::remove_file(dst_path);
                    return Err(format!("İndirme yazma hatası: {e}"));
                }
            }
            Err(e) => {
                drop(out_file);
                let _ = std::fs::remove_file(dst_path);
                return Err(format!("İndirme kesildi: {e}"));
            }
        }
    }

    if let Err(e) = out_file.flush().and_then(|_| out_file.sync_all()) {
        drop(out_file);
        let _ = std::fs::remove_file(dst_path);
        return Err(format!("Disk eşitleme hatası: {e}"));
    }
    drop(out_file);

    if let Some(exp) = expected_len {
        if total_written != exp {
            let _ = std::fs::remove_file(dst_path);
            return Err(format!(
                "İndirme eksik veya kesilmiş (beklenen {exp} bayt, alınan {total_written} bayt)."
            ));
        }
    }

    if magic_len < 2 || &magic != b"MZ" {
        let _ = std::fs::remove_file(dst_path);
        return Err(
            "İndirilen dosya geçerli bir Windows PE (MZ) çalıştırılabilir dosyası değil."
                .to_string(),
        );
    }
    if total_written <= MIN_VALID_PE_BYTES {
        let _ = std::fs::remove_file(dst_path);
        return Err(format!(
            "İndirilen dosya beklenenden küçük ({total_written} bayt); indirme reddedildi."
        ));
    }

    Ok(total_written)
}

fn build_check_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(READ_TIMEOUT))
        .build()
        .into()
}

fn build_download_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .http_status_as_error(true)
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_recv_response(Some(READ_TIMEOUT))
        .timeout_recv_body(Some(READ_TIMEOUT))
        .build()
        .into()
}

fn unique_update_tag() -> String {
    let pid = std::process::id();
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{pid}-{ts}")
}

/// Önceki güncellemelerden kalan `AnvilBrowser.old.exe` ve
/// `%TEMP%\AnvilBrowser-Setup-Update-*.exe` dosyalarını temizler.
pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let old = exe.with_extension("old.exe");
        if old.exists() {
            let _ = std::fs::remove_file(old);
        }
    }
    if let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                if name.starts_with("AnvilBrowser-Setup-Update-") && name.ends_with(".exe") {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }
}

/// GitHub API kotasına takılmadan en son sürümü `releases/latest` yönlendirmesinden denetler.
pub fn fetch_latest_release_event() -> UpdateEvent {
    let agent = build_check_agent();
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let latest_url = format!(
        "https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/releases/latest?_={ts}"
    );
    let ua = format!("AnvilBrowser/{CURRENT_VERSION}");

    let resp = match agent
        .head(&latest_url)
        .header("User-Agent", &ua)
        .header("Cache-Control", "no-cache")
        .header("Pragma", "no-cache")
        .call()
    {
        Ok(r) => r,
        Err(e) => return UpdateEvent::Error(format!("Güncelleme sunucusuna ulaşılamadı: {e}")),
    };

    let status = resp.status().as_u16();
    if status == 404 {
        return UpdateEvent::UpToDate;
    }
    if !(200..300).contains(&status) {
        return UpdateEvent::Error(format!("Güncelleme sunucusu HTTP {status} döndürdü."));
    }

    let final_url = resp.get_uri().to_string();
    let Some((_, tag_part)) = final_url.rsplit_once("/releases/tag/") else {
        return UpdateEvent::UpToDate;
    };
    let tag_name = tag_part
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    if tag_name.is_empty() || final_url.ends_with("/releases") {
        return UpdateEvent::UpToDate;
    }

    let Some(latest_ver) = parse_semver(&tag_name) else {
        return UpdateEvent::UpToDate;
    };
    if !is_newer_version(CURRENT_VERSION, &tag_name) {
        return UpdateEvent::UpToDate;
    }
    let version = format!("{}.{}.{}", latest_ver.0, latest_ver.1, latest_ver.2);

    let setup_name = format!("AnvilBrowser-Setup-{tag_name}.exe");
    let setup_url = format!(
        "https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/releases/download/{tag_name}/{setup_name}"
    );
    let portable_name = "AnvilBrowser-windows-x86_64.exe".to_string();
    let portable_url = format!(
        "https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/releases/download/{tag_name}/{portable_name}"
    );

    let (download_url, asset_name, is_setup_installer) =
        if head_asset_available(&agent, &setup_url, &ua) {
            (Some(setup_url), Some(setup_name), true)
        } else if head_asset_available(&agent, &portable_url, &ua) {
            (Some(portable_url), Some(portable_name), false)
        } else {
            (None, None, false)
        };

    UpdateEvent::Available(ReleaseInfo {
        version,
        tag_name,
        html_url: final_url,
        download_url,
        asset_name,
        is_setup_installer,
    })
}

fn head_asset_available(agent: &ureq::Agent, url: &str, ua: &str) -> bool {
    if !is_trusted_download_url(url) {
        return false;
    }
    match agent.head(url).header("User-Agent", ua).call() {
        Ok(resp) => {
            resp.status().is_success() && is_trusted_download_url(&resp.get_uri().to_string())
        }
        Err(_) => false,
    }
}

/// Arka plan iş parçacığında sürüm denetimi yapar ve arayüzü uyandırır.
pub fn check_for_updates_async(tx: Sender<UpdateEvent>, wake_ui: Arc<dyn Fn() + Send + Sync>) {
    std::thread::spawn(move || {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(fetch_latest_release_event));
        let ev = match res {
            Ok(ev) => ev,
            Err(_) => UpdateEvent::Error("Güncelleme denetimi sırasında hata oluştu.".to_string()),
        };
        let _ = tx.send(ev);
        wake_ui();
    });
}

/// Yeni sürümü arka planda indirir, doğrular ve kurulum tipine göre Setup'ı UAC ile başlatır
/// veya taşınabilir `.exe` dosyasını atomik yeniden adlandırma ile değiştirir.
pub fn download_and_install_async(
    download_url: String,
    is_setup_installer: bool,
    tx: Sender<UpdateEvent>,
    wake_ui: Arc<dyn Fn() + Send + Sync>,
) {
    std::thread::spawn(move || {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            download_and_install_worker(&download_url, is_setup_installer)
        }));
        let ev = match res {
            Ok(ev) => ev,
            Err(_) => UpdateEvent::DownloadError(
                "Güncelleme indirilirken beklenmeyen bir hata oluştu.".to_string(),
            ),
        };
        let _ = tx.send(ev);
        wake_ui();
    });
}

fn download_and_install_worker(download_url: &str, is_setup_installer: bool) -> UpdateEvent {
    if !is_trusted_download_url(download_url) {
        return UpdateEvent::DownloadError(
            "Güvenlik reddi: İndirme adresi güvenilir HTTPS GitHub Releases kaynağı değil."
                .to_string(),
        );
    }

    let agent = build_download_agent();
    let mut resp = match agent
        .get(download_url)
        .header("User-Agent", format!("AnvilBrowser/{CURRENT_VERSION}"))
        .call()
    {
        Ok(r) => r,
        Err(e) => return UpdateEvent::DownloadError(format!("İndirme hatası: {e}")),
    };

    let final_url = resp.get_uri().to_string();
    if !is_trusted_download_url(&final_url) {
        return UpdateEvent::DownloadError(
            "Güvenlik reddi: Güncelleme yönlendirmesi güvenilir olmayan bir adrese gitti."
                .to_string(),
        );
    }

    let expected_len = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok());

    let tag = unique_update_tag();
    let reader = resp
        .body_mut()
        .with_config()
        .limit(MAX_DOWNLOAD_BYTES + 1)
        .reader();

    if is_setup_installer {
        let setup_path = std::env::temp_dir().join(format!("AnvilBrowser-Setup-Update-{tag}.exe"));
        if let Err(e) = stream_and_verify_pe(reader, &setup_path, expected_len) {
            return UpdateEvent::DownloadError(e);
        }

        return match launch_elevated_setup(&setup_path) {
            Ok(()) => UpdateEvent::InstallerLaunched,
            Err(e) => {
                let _ = std::fs::remove_file(&setup_path);
                UpdateEvent::DownloadError(format!("Kurulum başlatılamadı: {e}"))
            }
        };
    }

    // Taşınabilir `.exe` atomik yer değiştirme
    let exe_path = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => return UpdateEvent::DownloadError(e.to_string()),
    };
    let new_path = exe_path.with_extension(format!("new.{tag}.exe"));
    if let Err(e) = stream_and_verify_pe(reader, &new_path, expected_len) {
        return UpdateEvent::DownloadError(e);
    }

    let old_path = exe_path.with_extension("old.exe");
    let _ = std::fs::remove_file(&old_path);
    if let Err(e) = std::fs::rename(&exe_path, &old_path) {
        let _ = std::fs::remove_file(&new_path);
        return UpdateEvent::DownloadError(format!(
            "Mevcut uygulama yeniden adlandırılamadı: {e}"
        ));
    }
    if let Err(e) = std::fs::rename(&new_path, &exe_path) {
        let _ = std::fs::rename(&old_path, &exe_path);
        let _ = std::fs::remove_file(&new_path);
        return UpdateEvent::DownloadError(format!("Yeni sürüm yerleştirilemedi: {e}"));
    }

    UpdateEvent::DownloadFinished(exe_path)
}

#[cfg(windows)]
fn launch_elevated_setup(setup_path: &Path) -> Result<(), String> {
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows_core::{w, HSTRING, PCWSTR};

    let path_str = setup_path.to_string_lossy();
    if path_str.is_empty() || path_str.contains('\0') {
        return Err("Geçersiz kurulum dosyası yolu.".to_string());
    }
    let file_w = HSTRING::from(path_str.as_ref());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        hwnd: HWND::default(),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file_w.as_ptr()),
        lpParameters: w!("/SILENT /CLOSEAPPLICATIONS"),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };

    match unsafe { ShellExecuteExW(&mut info) } {
        Ok(()) => Ok(()),
        Err(err) => {
            if err.code() == ERROR_CANCELLED.to_hresult() {
                Err("Kullanıcı UAC yönetici onayını iptal etti.".to_string())
            } else {
                Err(format!("Windows hatası: {err}"))
            }
        }
    }
}

#[cfg(not(windows))]
fn launch_elevated_setup(setup_path: &Path) -> Result<(), String> {
    std::process::Command::new(setup_path)
        .args(["/SILENT", "/CLOSEAPPLICATIONS"])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_path(label: &str) -> PathBuf {
        let tag = unique_update_tag();
        std::env::temp_dir().join(format!("anvil_browser_updater_test_{label}_{tag}.bin"))
    }

    fn synthetic_pe(total_len: usize) -> Vec<u8> {
        let mut data = vec![0u8; total_len];
        if total_len >= 2 {
            data[0] = b'M';
            data[1] = b'Z';
        }
        data
    }

    #[test]
    fn parse_semver_and_is_newer_version_behave_strictly() {
        assert_eq!(parse_semver("0.1.0"), Some((0, 1, 0)));
        assert_eq!(parse_semver("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_semver("V12.0.45"), Some((12, 0, 45)));
        assert_eq!(parse_semver("  v2.3.4  "), Some((2, 3, 4)));

        assert_eq!(parse_semver(""), None);
        assert_eq!(parse_semver("1.2"), None);
        assert_eq!(parse_semver("1.2.3.4"), None);
        assert_eq!(parse_semver("1.2.3-beta.1"), None);
        assert_eq!(parse_semver("1.2.3+build"), None);
        assert_eq!(parse_semver("vv1.2.3"), None);
        assert_eq!(parse_semver("abc"), None);
        assert_eq!(parse_semver("1.+2.3"), None);

        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.1.9", "0.2.0"));
        assert!(is_newer_version("0.9.9", "1.0.0"));
        assert!(!is_newer_version("0.1.0", "v0.1.0"));
        assert!(!is_newer_version("0.2.0", "0.1.9"));
        assert!(!is_newer_version("0.1.0", "v0.2.0-rc1"));
        assert!(!is_newer_version("invalid", "0.2.0"));
    }

    #[test]
    fn trusted_download_url_allows_only_expected_https_github_endpoints() {
        assert!(is_trusted_download_url(
            "https://github.com/mertdmrc8/AnvilBrowser/releases/download/v0.2.0/AnvilBrowser-Setup-v0.2.0.exe"
        ));
        assert!(is_trusted_download_url(
            "https://objects.githubusercontent.com/github-production-release-asset-2e65be/12345?sig=abc%2fdef"
        ));
        assert!(is_trusted_download_url(
            "https://release-assets.githubusercontent.com/asset/123"
        ));
        assert!(is_trusted_download_url(
            "https://github-releases.githubusercontent.com/asset/123"
        ));

        // HTTP downgrade
        assert!(!is_trusted_download_url(
            "http://github.com/mertdmrc8/AnvilBrowser/releases/download/v0.2.0/setup.exe"
        ));
        // Wrong host / lookalike
        assert!(!is_trusted_download_url(
            "https://evil.example.com/mertdmrc8/AnvilBrowser/releases/download/v0.2.0/setup.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://github.com.evil.com/mertdmrc8/AnvilBrowser/releases/download/v0.2.0/setup.exe"
        ));
        // Wrong repo
        assert!(!is_trusted_download_url(
            "https://github.com/mertdmrc8/OtherRepo/releases/download/v0.2.0/setup.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://github.com/mertdmrc8/AnvilBrowser/releases/download/"
        ));
        // Authority injection / backslash / port / traversal / encoded traversal
        assert!(!is_trusted_download_url(
            "https://github.com@evil.com/mertdmrc8/AnvilBrowser/releases/download/v0.2.0/setup.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://github.com\\evil.com/mertdmrc8/AnvilBrowser/releases/download/v0.2.0/setup.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://github.com:443/mertdmrc8/AnvilBrowser/releases/download/v0.2.0/setup.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://github.com/mertdmrc8/AnvilBrowser/releases/download/../../evil/setup.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://github.com/mertdmrc8/AnvilBrowser/releases/download/%2e%2e/evil.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://github.com/mertdmrc8/AnvilBrowser/releases/download/v0.2.0%2fevil.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://github.com/mertdmrc8/AnvilBrowser/releases/download/v0.2.0%5Cevil.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://github.com/mertdmrc8/AnvilBrowser/releases/download/v0.2.0/a\nb.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://objects.githubusercontent.com/"
        ));
    }

    #[test]
    fn stream_and_verify_pe_accepts_valid_and_cleans_up_on_every_error() {
        let valid_len = (MIN_VALID_PE_BYTES as usize) + 1024;
        let valid = synthetic_pe(valid_len);
        let ok_path = temp_test_path("ok");
        let written = stream_and_verify_pe(valid.as_slice(), &ok_path, Some(valid_len as u64))
            .expect("valid PE should succeed");
        assert_eq!(written, valid_len as u64);
        assert!(ok_path.exists());
        let _ = std::fs::remove_file(&ok_path);

        // Non-MZ payload rejected and removed
        let mut non_mz = vec![b'X'; valid_len];
        non_mz[0] = b'P';
        non_mz[1] = b'K';
        let bad_magic_path = temp_test_path("bad_magic");
        let err = stream_and_verify_pe(non_mz.as_slice(), &bad_magic_path, None)
            .expect_err("non-MZ must fail");
        assert!(err.contains("MZ"));
        assert!(!bad_magic_path.exists());

        // Too small payload (<= 100 KB) rejected and removed
        let small = synthetic_pe(MIN_VALID_PE_BYTES as usize);
        let small_path = temp_test_path("small");
        let err = stream_and_verify_pe(small.as_slice(), &small_path, None)
            .expect_err("<= 100 KB must fail");
        assert!(err.contains("küçük"));
        assert!(!small_path.exists());

        // Expected Content-Length <= 100 KB rejected upfront
        let small_hdr_path = temp_test_path("small_hdr");
        assert!(stream_and_verify_pe(valid.as_slice(), &small_hdr_path, Some(MIN_VALID_PE_BYTES)).is_err());
        assert!(!small_hdr_path.exists());

        // Content-Length mismatch rejected and removed
        let mismatch_path = temp_test_path("mismatch");
        let err = stream_and_verify_pe(valid.as_slice(), &mismatch_path, Some(valid_len as u64 + 16))
            .expect_err("mismatched Content-Length must fail");
        assert!(err.contains("eksik"));
        assert!(!mismatch_path.exists());
    }
}
