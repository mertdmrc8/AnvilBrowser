//! GitHub Releases tabanlı, API kota sınırsız (`403` içermeyen) Windows otomatik güncelleme modülü.
//!
//! `api.github.com` yerine doğrudan `https://github.com/{owner}/{repo}/releases/latest`
//! yönlendirmesini okuyarak en son sürümü tespit eder. Her yönlendirme adımı (`max_redirects(0)`)
//! istek gönderilmeden önce sıkı HTTPS izin listesinden geçirilir.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::config::AppPaths;

pub const GITHUB_OWNER: &str = "mertdmrc8";
pub const GITHUB_REPO: &str = "AnvilBrowser";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const MIN_VALID_PE_BYTES: u64 = 100 * 1024; // > 100 KB
const MAX_DOWNLOAD_BYTES: u64 = 256 * 1024 * 1024; // 256 MiB üst sınırı
const MAX_REDIRECT_HOPS: usize = 8;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const CHECK_GLOBAL_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_GLOBAL_TIMEOUT: Duration = Duration::from_secs(600);
const CHUNK_BYTES: usize = 64 * 1024;
const DOS_HEADER_BYTES: usize = 64;
const PE_LFANEW_OFFSET: usize = 0x3c;
const SETUP_PREFIX: &str = "AnvilBrowser-Setup-Update-";
const STALE_FORCE_CLEAN_AGE: Duration = Duration::from_secs(3600); // 1 saat
const STALE_OTHER_PID_AGE: Duration = Duration::from_secs(600); // 10 dk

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

/// `releases/latest` yönlendirme zincirinde yalnızca hedef deponun GitHub Releases sayfalarına izin verir.
pub(crate) fn is_trusted_release_page_url(url: &str) -> bool {
    let Some((host, path)) = parse_https_host_and_path(url) else {
        return false;
    };
    if host != "github.com" {
        return false;
    }
    let base = format!("/{GITHUB_OWNER}/{GITHUB_REPO}/releases");
    path == base || path == format!("{base}/latest") || path.starts_with(&format!("{base}/tag/"))
}

/// Yönlendirme sonundaki URL'nin gerçekten hedef deponun `/releases/tag/<tag>` sayfası olduğunu doğrular.
pub(crate) fn extract_verified_release_tag(final_url: &str) -> Option<String> {
    let (host, path) = parse_https_host_and_path(final_url)?;
    if host != "github.com" {
        return None;
    }
    let prefix = format!("/{GITHUB_OWNER}/{GITHUB_REPO}/releases/tag/");
    let tag = path.strip_prefix(&prefix)?.trim_end_matches('/').trim();
    if tag.is_empty() || tag.contains('/') {
        return None;
    }
    Some(tag.to_string())
}

/// `Location` başlığını mevcut URL'ye göre güvenli biçimde mutlak URL'ye çözümler.
pub(crate) fn resolve_redirect_url(current_url: &str, location: &str) -> Option<String> {
    let trimmed = location.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    url::Url::parse(current_url)
        .ok()?
        .join(trimmed)
        .ok()
        .map(String::from)
}

/// Kullanıcıya özel güncelleme klasörünü döndürür (`%LOCALAPPDATA%\AnvilBrowser\updates`).
pub fn updates_dir() -> PathBuf {
    AppPaths::default_windows().root().join("updates")
}

/// Çalışan kopyanın `unins000.exe` yanında veya `Program Files` altında kurulu olup olmadığını denetler.
pub fn is_installed_copy() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let has_uninstaller = exe.with_file_name("unins000.exe").is_file();
    let program_files = [
        std::env::var_os("ProgramFiles").map(PathBuf::from),
        std::env::var_os("ProgramFiles(x86)").map(PathBuf::from),
    ];
    is_installed_path(&exe, has_uninstaller, &program_files)
}

pub(crate) fn is_installed_path(
    exe_path: &Path,
    has_uninstaller: bool,
    program_files_dirs: &[Option<PathBuf>],
) -> bool {
    if has_uninstaller {
        return true;
    }
    let norm = |p: &Path| {
        p.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    };
    let exe_norm = norm(exe_path);
    for base in program_files_dirs.iter().flatten() {
        let base_norm = norm(base);
        if !base_norm.is_empty()
            && (exe_norm == base_norm || exe_norm.starts_with(&format!("{base_norm}\\")))
        {
            return true;
        }
    }
    exe_norm.contains("\\program files\\") || exe_norm.contains("\\program files (x86)\\")
}

fn open_exclusive_new_file(dst_path: &Path) -> std::io::Result<std::fs::File> {
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true).write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 0x0000_0001;
        opts.share_mode(FILE_SHARE_READ);
    }
    opts.open(dst_path)
}

/// Akışı 64 KB parçalar halinde yalnızca yeni oluşturulan (`create_new(true)`) `dst_path`
/// dosyasına yazar; DOS `MZ` + PE `PE\0\0` imzasını, `> 100 KB` alt sınırını, `<= 256 MiB`
/// üst sınırını ve varsa `Content-Length` tam eşitliğini doğrular.
/// `create_new` başarısız olursa mevcut dosyayı silmez; yalnızca kendi oluşturduğu dosyayı hata anında siler.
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

    let mut out_file = open_exclusive_new_file(dst_path)
        .map_err(|e| format!("Geçici güncelleme dosyası oluşturulamadı: {e}"))?;

    let mut limited = reader.take(MAX_DOWNLOAD_BYTES + 1);
    let mut buf = vec![0u8; CHUNK_BYTES];
    let mut total_written: u64 = 0;
    let mut dos_header = [0u8; DOS_HEADER_BYTES];
    let mut dos_len = 0usize;

    let result = (|| -> Result<u64, String> {
        loop {
            match limited.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    total_written += n as u64;
                    if total_written > MAX_DOWNLOAD_BYTES {
                        return Err(
                            "İndirme 256 MB güvenlik sınırını aştığı için iptal edildi.".to_string(),
                        );
                    }
                    if dos_len < DOS_HEADER_BYTES {
                        let take = (DOS_HEADER_BYTES - dos_len).min(n);
                        dos_header[dos_len..dos_len + take].copy_from_slice(&buf[..take]);
                        dos_len += take;
                    }
                    out_file
                        .write_all(&buf[..n])
                        .map_err(|e| format!("İndirme yazma hatası: {e}"))?;
                }
                Err(e) => return Err(format!("İndirme kesildi: {e}")),
            }
        }

        out_file
            .flush()
            .and_then(|_| out_file.sync_all())
            .map_err(|e| format!("Disk eşitleme hatası: {e}"))?;

        if let Some(exp) = expected_len {
            if total_written != exp {
                return Err(format!(
                    "İndirme eksik veya kesilmiş (beklenen {exp} bayt, alınan {total_written} bayt)."
                ));
            }
        }

        if total_written <= MIN_VALID_PE_BYTES {
            return Err(format!(
                "İndirilen dosya beklenenden küçük ({total_written} bayt); indirme reddedildi."
            ));
        }

        if dos_len < DOS_HEADER_BYTES || &dos_header[0..2] != b"MZ" {
            return Err(
                "İndirilen dosya geçerli bir Windows PE (MZ) çalıştırılabilir dosyası değil."
                    .to_string(),
            );
        }

        let e_lfanew = u32::from_le_bytes([
            dos_header[PE_LFANEW_OFFSET],
            dos_header[PE_LFANEW_OFFSET + 1],
            dos_header[PE_LFANEW_OFFSET + 2],
            dos_header[PE_LFANEW_OFFSET + 3],
        ]) as u64;
        if e_lfanew < DOS_HEADER_BYTES as u64
            || e_lfanew
                .checked_add(4)
                .is_none_or(|end| end > total_written)
        {
            return Err("İndirilen dosya geçerli bir PE başlık ofsetine sahip değil.".to_string());
        }

        let mut pe_sig = [0u8; 4];
        out_file
            .seek(SeekFrom::Start(e_lfanew))
            .and_then(|_| out_file.read_exact(&mut pe_sig))
            .map_err(|e| format!("PE imzası okunamadı: {e}"))?;
        if &pe_sig != b"PE\0\0" {
            return Err(
                "İndirilen dosya geçerli bir Windows PE (PE\\0\\0) imzasına sahip değil."
                    .to_string(),
            );
        }

        Ok(total_written)
    })();

    drop(out_file);
    if result.is_err() {
        let _ = std::fs::remove_file(dst_path);
    }
    result
}

fn build_check_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(CHECK_GLOBAL_TIMEOUT))
        .build()
        .into()
}

fn build_download_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_recv_response(Some(READ_TIMEOUT))
        .timeout_per_read(Some(READ_TIMEOUT))
        .timeout_global(Some(DOWNLOAD_GLOBAL_TIMEOUT))
        .build()
        .into()
}

fn call_with_validated_redirects(
    agent: &ureq::Agent,
    is_head: bool,
    initial_url: &str,
    ua: &str,
    no_cache: bool,
    accept_identity: bool,
    validator: impl Fn(&str) -> bool,
) -> Result<(ureq::http::Response<ureq::Body>, String), String> {
    let mut current = initial_url.to_string();
    for hop in 0..=MAX_REDIRECT_HOPS {
        if !validator(&current) {
            return Err(
                "Güvenlik reddi: İstek güvenilir olmayan bir HTTPS adresine engellendi."
                    .to_string(),
            );
        }
        let resp = if is_head {
            let mut req = agent.head(&current).header("User-Agent", ua);
            if no_cache {
                req = req
                    .header("Cache-Control", "no-cache")
                    .header("Pragma", "no-cache");
            }
            req.call()
        } else {
            let mut req = agent.get(&current).header("User-Agent", ua);
            if accept_identity {
                req = req.header("Accept-Encoding", "identity");
            }
            req.call()
        }
        .map_err(|e| format!("Bağlantı hatası: {e}"))?;

        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop >= MAX_REDIRECT_HOPS {
                return Err("Güncelleme sunucusu çok fazla yönlendirme döndürdü.".to_string());
            }
            let Some(loc) = resp.headers().get("location").and_then(|v| v.to_str().ok()) else {
                return Err("Yönlendirme yanıtında Location başlığı eksik.".to_string());
            };
            let Some(next_url) = resolve_redirect_url(&current, loc) else {
                return Err("Geçersiz yönlendirme adresi reddedildi.".to_string());
            };
            if !validator(&next_url) {
                return Err(
                    "Güvenlik reddi: Güncelleme yönlendirmesi güvenilir olmayan bir adrese gitti."
                        .to_string(),
                );
            }
            current = next_url;
            continue;
        }

        return Ok((resp, current));
    }
    Err("Güncelleme sunucusu çok fazla yönlendirme döndürdü.".to_string())
}

fn unique_update_tag() -> String {
    let pid = std::process::id();
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{pid}-{ts}")
}

fn parse_embedded_pid(tag_tail: &str) -> Option<u32> {
    tag_tail.split('-').next()?.parse::<u32>().ok()
}

pub(crate) fn should_cleanup_stale_file(
    file_name: &str,
    exe_new_prefix: Option<&str>,
    current_pid: u32,
    age: Option<Duration>,
) -> bool {
    let tag_tail = if let Some(rest) = file_name.strip_prefix(SETUP_PREFIX) {
        rest.strip_suffix(".exe")
    } else if let Some(prefix) = exe_new_prefix {
        file_name
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(".exe"))
    } else {
        None
    };

    let Some(tail) = tag_tail else {
        return false;
    };
    let Some(age) = age else {
        return false;
    };
    if age >= STALE_FORCE_CLEAN_AGE {
        return true;
    }
    matches!(parse_embedded_pid(tail), Some(pid) if pid != current_pid && age >= STALE_OTHER_PID_AGE)
}

fn cleanup_stale_dir(dir: &Path, exe_new_prefix: Option<&str>, current_pid: u32) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let name_os = entry.file_name();
        let Some(name) = name_os.to_str() else {
            continue;
        };
        let age = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|m| now.duration_since(m).ok());
        if should_cleanup_stale_file(name, exe_new_prefix, current_pid, age) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Önceki güncellemelerden kalan `*.old.exe`, yetim `*.new.*.exe` ve eski
/// `AnvilBrowser-Setup-Update-*.exe` dosyalarını güvenli yaş/PID kurallarıyla temizler.
pub fn cleanup_old_binary() {
    let current_pid = std::process::id();
    if let Ok(exe) = std::env::current_exe() {
        let old = exe.with_extension("old.exe");
        if old.exists() {
            let _ = std::fs::remove_file(old);
        }
        if let (Some(parent), Some(stem)) = (exe.parent(), exe.file_stem().and_then(|s| s.to_str()))
        {
            let prefix = format!("{stem}.new.");
            cleanup_stale_dir(parent, Some(&prefix), current_pid);
        }
    }
    cleanup_stale_dir(&updates_dir(), None, current_pid);
    cleanup_stale_dir(&std::env::temp_dir(), None, current_pid);
}

/// GitHub API kotasına takılmadan en son sürümü `releases/latest` yönlendirmesinden denetler.
pub fn fetch_latest_release_event() -> UpdateEvent {
    let agent = build_check_agent();
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let latest_url =
        format!("https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/releases/latest?_={ts}");
    let ua = format!("AnvilBrowser/{CURRENT_VERSION}");

    let (resp, final_url) = match call_with_validated_redirects(
        &agent,
        true,
        &latest_url,
        &ua,
        true,
        false,
        is_trusted_release_page_url,
    ) {
        Ok(res) => res,
        Err(e) => return UpdateEvent::Error(format!("Güncelleme sunucusuna ulaşılamadı: {e}")),
    };

    let status = resp.status().as_u16();
    if status == 404 {
        return UpdateEvent::UpToDate;
    }
    if !(200..300).contains(&status) {
        return UpdateEvent::Error(format!("Güncelleme sunucusu HTTP {status} döndürdü."));
    }

    let Some(tag_name) = extract_verified_release_tag(&final_url) else {
        return UpdateEvent::UpToDate;
    };
    let Some(latest_ver) = parse_semver(&tag_name) else {
        return UpdateEvent::UpToDate;
    };
    if !is_newer_version(CURRENT_VERSION, &tag_name) {
        return UpdateEvent::UpToDate;
    }

    let version = format!("{}.{}.{}", latest_ver.0, latest_ver.1, latest_ver.2);
    let setup_name = format!("AnvilBrowser-Setup-v{version}.exe");
    let setup_url = format!(
        "https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/releases/download/{tag_name}/{setup_name}"
    );
    let portable_name = "AnvilBrowser-windows-x86_64.exe".to_string();
    let portable_url = format!(
        "https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/releases/download/{tag_name}/{portable_name}"
    );

    let (download_url, asset_name, is_setup_installer) = if is_installed_copy() {
        // Kurulu kopyada asla Program Files içinde taşınabilir rename deneme.
        if head_asset_available(&agent, &setup_url, &ua) {
            (Some(setup_url), Some(setup_name), true)
        } else {
            (None, None, false)
        }
    } else if head_asset_available(&agent, &portable_url, &ua) {
        (Some(portable_url), Some(portable_name), false)
    } else if head_asset_available(&agent, &setup_url, &ua) {
        (Some(setup_url), Some(setup_name), true)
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
    match call_with_validated_redirects(
        agent,
        true,
        url,
        ua,
        false,
        false,
        is_trusted_download_url,
    ) {
        Ok((resp, _final_url)) => resp.status().is_success(),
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
    owner_hwnd: isize,
    tx: Sender<UpdateEvent>,
    wake_ui: Arc<dyn Fn() + Send + Sync>,
) {
    std::thread::spawn(move || {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            download_and_install_worker(&download_url, is_setup_installer, owner_hwnd)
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

fn download_and_install_worker(
    download_url: &str,
    is_setup_installer: bool,
    owner_hwnd: isize,
) -> UpdateEvent {
    if !is_trusted_download_url(download_url) {
        return UpdateEvent::DownloadError(
            "Güvenlik reddi: İndirme adresi güvenilir HTTPS GitHub Releases kaynağı değil."
                .to_string(),
        );
    }
    if !is_setup_installer && is_installed_copy() {
        return UpdateEvent::DownloadError(
            "Kurulu sürüm yalnızca Setup paketi ile güncellenebilir.".to_string(),
        );
    }

    let agent = build_download_agent();
    let ua = format!("AnvilBrowser/{CURRENT_VERSION}");
    let (mut resp, final_url) = match call_with_validated_redirects(
        &agent,
        false,
        download_url,
        &ua,
        false,
        true,
        is_trusted_download_url,
    ) {
        Ok(res) => res,
        Err(e) => return UpdateEvent::DownloadError(format!("İndirme hatası: {e}")),
    };

    if !is_trusted_download_url(&final_url) {
        return UpdateEvent::DownloadError(
            "Güvenlik reddi: Güncelleme yönlendirmesi güvenilir olmayan bir adrese gitti."
                .to_string(),
        );
    }

    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return UpdateEvent::DownloadError(format!("İndirme sunucusu HTTP {status} döndürdü."));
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
        let dir = updates_dir();
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return UpdateEvent::DownloadError(format!("Güncelleme klasörü oluşturulamadı: {e}"));
        }
        let setup_path = dir.join(format!("{SETUP_PREFIX}{tag}.exe"));
        if let Err(e) = stream_and_verify_pe(reader, &setup_path, expected_len) {
            return UpdateEvent::DownloadError(e);
        }

        return match launch_elevated_setup(&setup_path, owner_hwnd) {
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
fn launch_elevated_setup(setup_path: &Path, owner_hwnd: isize) -> Result<(), String> {
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND, S_FALSE, S_OK};
    use windows::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows::Win32::UI::Shell::{ShellExecuteExW, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows_core::{w, HSTRING, PCWSTR};

    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    let path_str = setup_path.to_string_lossy();
    if path_str.is_empty() || path_str.contains('\0') {
        return Err("Geçersiz kurulum dosyası yolu.".to_string());
    }

    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let _com_guard = ComGuard(hr == S_OK || hr == S_FALSE);

    let file_w = HSTRING::from(path_str.as_ref());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        hwnd: HWND(owner_hwnd as *mut _),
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
fn launch_elevated_setup(setup_path: &Path, _owner_hwnd: isize) -> Result<(), String> {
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
        if total_len >= 0x84 {
            data[0] = b'M';
            data[1] = b'Z';
            data[PE_LFANEW_OFFSET..PE_LFANEW_OFFSET + 4].copy_from_slice(&0x80u32.to_le_bytes());
            data[0x80..0x84].copy_from_slice(b"PE\0\0");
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

        assert!(!is_trusted_download_url(
            "http://github.com/mertdmrc8/AnvilBrowser/releases/download/v0.2.0/setup.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://evil.example.com/mertdmrc8/AnvilBrowser/releases/download/v0.2.0/setup.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://github.com.evil.com/mertdmrc8/AnvilBrowser/releases/download/v0.2.0/setup.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://github.com/mertdmrc8/OtherRepo/releases/download/v0.2.0/setup.exe"
        ));
        assert!(!is_trusted_download_url(
            "https://github.com/mertdmrc8/AnvilBrowser/releases/download/"
        ));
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
    fn release_page_validation_and_redirect_resolution_reject_untrusted_targets() {
        assert!(is_trusted_release_page_url(
            "https://github.com/mertdmrc8/AnvilBrowser/releases/latest?_=123"
        ));
        assert!(is_trusted_release_page_url(
            "https://github.com/mertdmrc8/AnvilBrowser/releases/tag/v0.2.0"
        ));
        assert!(is_trusted_release_page_url(
            "https://github.com/mertdmrc8/AnvilBrowser/releases"
        ));
        assert!(!is_trusted_release_page_url(
            "https://evil.example.com/mertdmrc8/AnvilBrowser/releases/tag/v0.2.0"
        ));
        assert!(!is_trusted_release_page_url(
            "https://github.com/mertdmrc8/OtherRepo/releases/tag/v0.2.0"
        ));

        assert_eq!(
            extract_verified_release_tag(
                "https://github.com/mertdmrc8/AnvilBrowser/releases/tag/v0.2.0"
            ),
            Some("v0.2.0".to_string())
        );
        assert_eq!(
            extract_verified_release_tag(
                "https://github.com/mertdmrc8/AnvilBrowser/releases"
            ),
            None
        );
        assert_eq!(
            extract_verified_release_tag(
                "https://github.com/mertdmrc8/OtherRepo/releases/tag/v9.9.9"
            ),
            None
        );
        assert_eq!(
            extract_verified_release_tag(
                "https://evil.com/mertdmrc8/AnvilBrowser/releases/tag/v9.9.9"
            ),
            None
        );

        assert_eq!(
            resolve_redirect_url(
                "https://github.com/mertdmrc8/AnvilBrowser/releases/latest",
                "/mertdmrc8/AnvilBrowser/releases/tag/v0.2.0"
            ),
            Some("https://github.com/mertdmrc8/AnvilBrowser/releases/tag/v0.2.0".to_string())
        );
        assert_eq!(
            resolve_redirect_url(
                "https://github.com/mertdmrc8/AnvilBrowser/releases/latest",
                "http://evil.com/bad"
            ),
            Some("http://evil.com/bad".to_string())
        );
        assert!(!is_trusted_release_page_url("http://evil.com/bad"));
        assert_eq!(
            resolve_redirect_url(
                "https://github.com/mertdmrc8/AnvilBrowser/releases/latest",
                "bad\r\nheader"
            ),
            None
        );
    }

    #[test]
    fn installed_path_and_stale_cleanup_rules_protect_active_downloads() {
        let pf = [
            Some(PathBuf::from(r"C:\Program Files")),
            Some(PathBuf::from(r"C:\Program Files (x86)")),
        ];
        assert!(is_installed_path(
            Path::new(r"C:\Program Files\AnvilBrowser\AnvilBrowser.exe"),
            false,
            &pf
        ));
        assert!(is_installed_path(
            Path::new(r"D:\Custom\AnvilBrowser\AnvilBrowser.exe"),
            true,
            &pf
        ));
        assert!(!is_installed_path(
            Path::new(r"D:\Portable\AnvilBrowser.exe"),
            false,
            &pf
        ));

        let setup_same = "AnvilBrowser-Setup-Update-100-999.exe";
        let setup_other = "AnvilBrowser-Setup-Update-200-999.exe";
        assert!(!should_cleanup_stale_file(
            setup_same,
            None,
            100,
            Some(Duration::from_secs(30))
        ));
        assert!(!should_cleanup_stale_file(
            setup_other,
            None,
            100,
            Some(Duration::from_secs(60))
        ));
        assert!(should_cleanup_stale_file(
            setup_other,
            None,
            100,
            Some(Duration::from_secs(600))
        ));
        assert!(should_cleanup_stale_file(
            setup_same,
            None,
            100,
            Some(Duration::from_secs(3600))
        ));
        assert!(should_cleanup_stale_file(
            "AnvilBrowser.new.200-999.exe",
            Some("AnvilBrowser.new."),
            100,
            Some(Duration::from_secs(600))
        ));
        assert!(!should_cleanup_stale_file(
            "unrelated.exe",
            Some("AnvilBrowser.new."),
            100,
            Some(Duration::from_secs(7200))
        ));
    }

    #[test]
    fn stream_and_verify_pe_checks_signature_exclusivity_and_cleans_up_on_error() {
        let valid_len = (MIN_VALID_PE_BYTES as usize) + 1024;
        let valid = synthetic_pe(valid_len);
        let ok_path = temp_test_path("ok");
        let written = stream_and_verify_pe(valid.as_slice(), &ok_path, Some(valid_len as u64))
            .expect("valid PE should succeed");
        assert_eq!(written, valid_len as u64);
        assert!(ok_path.exists());

        // create_new(true): existing file must NOT be overwritten or deleted
        let err = stream_and_verify_pe(valid.as_slice(), &ok_path, None)
            .expect_err("existing dst_path must fail create_new");
        assert!(err.contains("oluşturulamadı"));
        assert!(ok_path.exists());
        let _ = std::fs::remove_file(&ok_path);

        // MZ present but missing PE\0\0 signature rejected and deleted
        let mut bad_pe = synthetic_pe(valid_len);
        bad_pe[0x80..0x84].copy_from_slice(b"NOPE");
        let bad_pe_path = temp_test_path("bad_pe");
        let err = stream_and_verify_pe(bad_pe.as_slice(), &bad_pe_path, None)
            .expect_err("invalid PE signature must fail");
        assert!(err.contains("PE"));
        assert!(!bad_pe_path.exists());

        // Out-of-bounds e_lfanew rejected and deleted
        let mut bad_off = synthetic_pe(valid_len);
        bad_off[PE_LFANEW_OFFSET..PE_LFANEW_OFFSET + 4].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
        let bad_off_path = temp_test_path("bad_off");
        assert!(stream_and_verify_pe(bad_off.as_slice(), &bad_off_path, None).is_err());
        assert!(!bad_off_path.exists());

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

        // Content-Length mismatch rejected and removed
        let mismatch_path = temp_test_path("mismatch");
        let err = stream_and_verify_pe(valid.as_slice(), &mismatch_path, Some(valid_len as u64 + 16))
            .expect_err("mismatched Content-Length must fail");
        assert!(err.contains("eksik"));
        assert!(!mismatch_path.exists());
    }
}
