//! GitHub Releases tabanlı, API kota sınırsız (`403` içermeyen) Windows otomatik güncelleme modülü.
//!
//! `api.github.com` yerine doğrudan `https://github.com/{owner}/{repo}/releases/latest`
//! yönlendirmesini okuyarak en son sürümü tespit eder. Her yönlendirme adımı (`max_redirects(0)`)
//! istek gönderilmeden önce sıkı HTTPS izin listesinden geçirilir.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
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
const SILENT_CHECK_COOLDOWN_SECS: u64 = 12 * 3600; // 12 saat
const PROGRESS_THROTTLE_BYTES: u64 = 256 * 1024;
const MAX_SHA256SUMS_BYTES: u64 = 256 * 1024;
const MAX_RELEASE_API_BYTES: u64 = 128 * 1024;
const MAX_RELEASE_NOTES_CHARS: usize = 1200;
const INNO_UNINSTALL_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{BC62C329-58B9-4CF7-8D80-063DE8A24C3E}_is1";

const SHA256_INIT: [u32; 8] = [
    0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a,
    0x510e_527f, 0x9b05_688c, 0x1f83_d9ab, 0x5be0_cd19,
];

const SHA256_K: [u32; 64] = [
    0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4, 0xab1c_5ed5,
    0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe, 0x9bdc_06a7, 0xc19b_f174,
    0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f, 0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da,
    0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7, 0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967,
    0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc, 0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85,
    0xa2bf_e8a1, 0xa81a_664b, 0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070,
    0x19a4_c116, 0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
    0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7, 0xc671_78f2,
];

/// Pure-Rust RFC 6234 / FIPS 180-4 SHA-256 streaming hasher.
#[derive(Clone, Debug)]
pub struct Sha256Hasher {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_len: u64,
}

impl Default for Sha256Hasher {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256Hasher {
    pub fn new() -> Self {
        Self {
            state: SHA256_INIT,
            buf: [0u8; 64],
            buf_len: 0,
            total_len: 0,
        }
    }

    pub fn update(&mut self, data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u64);
        let mut offset = 0usize;
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            offset += take;
            if self.buf_len == 64 {
                let block = self.buf;
                compress_sha256_block(&mut self.state, &block);
                self.buf_len = 0;
            }
        }
        while offset + 64 <= data.len() {
            let block: &[u8; 64] = data[offset..offset + 64].try_into().expect("64 bytes");
            compress_sha256_block(&mut self.state, block);
            offset += 64;
        }
        if offset < data.len() {
            let rem = data.len() - offset;
            self.buf[..rem].copy_from_slice(&data[offset..]);
            self.buf_len = rem;
        }
    }

    pub fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total_len.wrapping_mul(8);
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buf[self.buf_len..64].fill(0);
            let block = self.buf;
            compress_sha256_block(&mut self.state, &block);
            self.buf_len = 0;
        }
        self.buf[self.buf_len..56].fill(0);
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buf;
        compress_sha256_block(&mut self.state, &block);

        let mut out = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    pub fn finalize_hex(self) -> String {
        let digest = self.finalize();
        let mut hex = String::with_capacity(64);
        for b in digest {
            use std::fmt::Write;
            let _ = write!(&mut hex, "{b:02x}");
        }
        hex
    }
}

fn compress_sha256_block(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0u32; 64];
    for i in 0..16 {
        w[i] = u32::from_be_bytes([
            block[i * 4],
            block[i * 4 + 1],
            block[i * 4 + 2],
            block[i * 4 + 3],
        ]);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }

    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ ((!e) & g);
        let temp1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA256_K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let temp2 = s0.wrapping_add(maj);

        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(temp1);
        d = c;
        c = b;
        b = a;
        a = temp1.wrapping_add(temp2);
    }

    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    state[4] = state[4].wrapping_add(e);
    state[5] = state[5].wrapping_add(f);
    state[6] = state[6].wrapping_add(g);
    state[7] = state[7].wrapping_add(h);
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256Hasher::new();
    hasher.update(data);
    hasher.finalize_hex()
}

/// Parses standard `sha256sum` output (`<64-hex>  <filename>` or `<64-hex> *<filename>`)
/// and returns the lowercase 64-char digest matching `expected_filename`.
pub fn parse_sha256sums(content: &str, expected_filename: &str) -> Option<String> {
    let target = expected_filename.trim();
    if target.is_empty() {
        return None;
    }
    for raw_line in content.lines() {
        let line = raw_line.strip_prefix('\u{feff}').unwrap_or(raw_line).trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((digest_raw, rest)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let digest = digest_raw.trim();
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let filename_raw = rest.trim_start();
        let filename = filename_raw
            .strip_prefix('*')
            .unwrap_or(filename_raw)
            .strip_prefix("./")
            .unwrap_or(filename_raw.strip_prefix('*').unwrap_or(filename_raw))
            .trim();
        if filename == target {
            return Some(digest.to_ascii_lowercase());
        }
    }
    None
}

/// Sessiz güncelleme denetiminin 12 saatlik bekleme süresini doldurup doldurmadığını döndürür.
pub fn should_run_silent_check(last_check_secs: u64, now_secs: u64) -> bool {
    last_check_secs == 0 || now_secs.saturating_sub(last_check_secs) >= SILENT_CHECK_COOLDOWN_SECS
}

fn portable_asset_name() -> &'static str {
    #[cfg(target_arch = "aarch64")]
    {
        "AnvilBrowser-windows-aarch64.exe"
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        "AnvilBrowser-windows-x86_64.exe"
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub tag_name: String,
    pub html_url: String,
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
    pub is_setup_installer: bool,
    pub release_notes: String,
    pub expected_sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthenticodeStatus {
    /// Valid Authenticode digital signature verified by Windows `WinVerifyTrust`.
    SignedValid,
    /// Unsigned community build (`TRUST_E_NOSIGNATURE`); integrity relies on SHA-256 checksum.
    UnsignedCommunity,
    /// Present signature is tampered, revoked, untrusted, or otherwise invalid — fail closed.
    Invalid(String),
}

#[derive(Debug)]
pub enum UpdateEvent {
    UpToDate,
    Available(ReleaseInfo),
    Error(String),
    DownloadProgress {
        bytes_received: u64,
        total_bytes: Option<u64>,
    },
    /// Kurulum sihirbazı başlatıldı — uygulama kapanıp güncellemeye izin vermeli.
    InstallerLaunched {
        authenticode_signed: bool,
    },
    /// Taşınabilir `.exe` güncellendi — yeni binary yeniden başlatılabilir.
    DownloadFinished {
        path: PathBuf,
        authenticode_signed: bool,
    },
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

pub(crate) fn is_trusted_release_api_url(url: &str) -> bool {
    let Some((host, path)) = parse_https_host_and_path(url) else {
        return false;
    };
    if host != "api.github.com" {
        return false;
    }
    let prefix = format!("/repos/{GITHUB_OWNER}/{GITHUB_REPO}/releases/tags/");
    let Some(tag) = path.strip_prefix(&prefix) else {
        return false;
    };
    !tag.is_empty() && !tag.contains('/')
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

/// Çalışan kopyanın kullanıcı bazlı (`%LOCALAPPDATA%` veya HKCU) mu yoksa makine genelinde
/// (`Program Files` / HKLM) mi kurulu olduğunu tespit eder.
pub fn is_per_user_install() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let program_files = [
        std::env::var_os("ProgramFiles").map(PathBuf::from),
        std::env::var_os("ProgramFiles(x86)").map(PathBuf::from),
    ];
    let (has_hkcu, has_hklm) = query_inno_uninstall_scope();
    is_per_user_install_path(
        &exe,
        local_app_data.as_deref(),
        &program_files,
        has_hkcu,
        has_hklm,
    )
}

pub(crate) fn is_per_user_install_path(
    exe_path: &Path,
    local_app_data: Option<&Path>,
    program_files_dirs: &[Option<PathBuf>],
    has_hkcu_uninstall: bool,
    has_hklm_uninstall: bool,
) -> bool {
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
            return false;
        }
    }
    if exe_norm.contains("\\program files\\") || exe_norm.contains("\\program files (x86)\\") {
        return false;
    }
    if let Some(local) = local_app_data {
        let local_norm = norm(local);
        if !local_norm.is_empty()
            && (exe_norm == local_norm || exe_norm.starts_with(&format!("{local_norm}\\")))
        {
            return true;
        }
    }
    has_hkcu_uninstall && !has_hklm_uninstall
}

#[cfg(windows)]
fn query_inno_uninstall_scope() -> (bool, bool) {
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
    };
    use windows_core::HSTRING;

    let subkey = HSTRING::from(INNO_UNINSTALL_SUBKEY);
    let check_root = |root: HKEY| -> bool {
        let mut hkey = HKEY::default();
        let ok = unsafe { RegOpenKeyExW(root, &subkey, Some(0), KEY_READ, &mut hkey) }.is_ok();
        if ok && !hkey.is_invalid() {
            unsafe {
                let _ = RegCloseKey(hkey);
            }
        }
        ok
    };
    (check_root(HKEY_CURRENT_USER), check_root(HKEY_LOCAL_MACHINE))
}

#[cfg(not(windows))]
fn query_inno_uninstall_scope() -> (bool, bool) {
    (false, false)
}

/// Verifies Windows Authenticode signature using `WinVerifyTrust` (`wintrust.dll`).
/// Distinguishes unsigned community builds (`TRUST_E_NOSIGNATURE` -> `UnsignedCommunity`)
/// from tampered, revoked, expired, or untrusted signatures (`Invalid` -> fail closed).
#[cfg(windows)]
pub fn verify_authenticode_signature(path: &Path) -> AuthenticodeStatus {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt as _;
    use windows::Win32::Foundation::GetLastError;

    const WTD_UI_NONE: u32 = 2;
    const WTD_REVOKE_WHOLECHAIN: u32 = 1;
    const WTD_CHOICE_FILE: u32 = 1;
    const WTD_STATEACTION_VERIFY: u32 = 1;
    const WTD_STATEACTION_CLOSE: u32 = 2;
    const WTD_CACHE_ONLY_URL_RETRIEVAL: u32 = 0x0000_1000;

    const TRUST_E_NOSIGNATURE: u32 = 0x800B_0100;
    const TRUST_E_PROVIDER_UNKNOWN: u32 = 0x800B_0001;
    const TRUST_E_SUBJECT_FORM_UNKNOWN: u32 = 0x800B_0003;

    #[repr(C)]
    #[allow(clippy::upper_case_acronyms)]
    struct GUID {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    #[repr(C)]
    #[allow(clippy::upper_case_acronyms)]
    struct WINTRUST_FILE_INFO {
        cb_struct: u32,
        pcwsz_file_path: *const u16,
        h_file: isize,
        pg_known_subject: *mut GUID,
    }

    #[repr(C)]
    #[allow(clippy::upper_case_acronyms)]
    struct WINTRUST_DATA {
        cb_struct: u32,
        p_policy_callback_data: *mut c_void,
        p_sip_client_data: *mut c_void,
        dw_ui_choice: u32,
        fdw_revocation_checks: u32,
        dw_union_choice: u32,
        p_file: *mut WINTRUST_FILE_INFO,
        dw_state_action: u32,
        h_wvt_state_data: isize,
        pwsz_url_reference: *const u16,
        dw_prov_flags: u32,
        dw_ui_context: u32,
        p_signature_settings: *mut c_void,
    }

    #[link(name = "wintrust")]
    extern "system" {
        fn WinVerifyTrust(hwnd: isize, pg_action_id: *mut GUID, p_wvt_data: *mut c_void) -> i32;
    }

    // WINTRUST_ACTION_GENERIC_VERIFY_V2 = {00AAC56B-CD44-11d0-8CC2-00C04FC295EE}
    let mut action_guid = GUID {
        data1: 0x00AA_C56B,
        data2: 0xCD44,
        data3: 0x11D0,
        data4: [0x8C, 0xC2, 0x00, 0xC0, 0x4F, 0xC2, 0x95, 0xEE],
    };

    let wide_path: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut file_info = WINTRUST_FILE_INFO {
        cb_struct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwsz_file_path: wide_path.as_ptr(),
        h_file: 0,
        pg_known_subject: std::ptr::null_mut(),
    };
    let mut trust_data = WINTRUST_DATA {
        cb_struct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        p_policy_callback_data: std::ptr::null_mut(),
        p_sip_client_data: std::ptr::null_mut(),
        dw_ui_choice: WTD_UI_NONE,
        fdw_revocation_checks: WTD_REVOKE_WHOLECHAIN,
        dw_union_choice: WTD_CHOICE_FILE,
        p_file: &mut file_info,
        dw_state_action: WTD_STATEACTION_VERIFY,
        h_wvt_state_data: 0,
        pwsz_url_reference: std::ptr::null(),
        dw_prov_flags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        dw_ui_context: 0,
        p_signature_settings: std::ptr::null_mut(),
    };

    let status_i32 = unsafe {
        WinVerifyTrust(
            -1isize, // INVALID_HANDLE_VALUE -> no UI
            &mut action_guid,
            &mut trust_data as *mut _ as *mut c_void,
        )
    };
    let last_err = unsafe { GetLastError().0 };

    // Always close WinVerifyTrust state handle.
    trust_data.dw_state_action = WTD_STATEACTION_CLOSE;
    unsafe {
        let _ = WinVerifyTrust(
            -1isize,
            &mut action_guid,
            &mut trust_data as *mut _ as *mut c_void,
        );
    }

    let status_u32 = status_i32 as u32;
    if status_u32 == 0 {
        AuthenticodeStatus::SignedValid
    } else if status_u32 == TRUST_E_NOSIGNATURE {
        if matches!(
            last_err,
            TRUST_E_NOSIGNATURE | TRUST_E_SUBJECT_FORM_UNKNOWN | TRUST_E_PROVIDER_UNKNOWN | 0
        ) {
            AuthenticodeStatus::UnsignedCommunity
        } else {
            AuthenticodeStatus::Invalid(format!("kod 0x{last_err:08X}"))
        }
    } else {
        AuthenticodeStatus::Invalid(format!("kod 0x{status_u32:08X}"))
    }
}

#[cfg(not(windows))]
pub fn verify_authenticode_signature(_path: &Path) -> AuthenticodeStatus {
    AuthenticodeStatus::UnsignedCommunity
}

/// Converts raw GitHub release Markdown body into bounded plain text suitable for UI display.
pub fn sanitize_release_notes(raw: &str, max_chars: usize) -> String {
    if raw.trim().is_empty() || max_chars == 0 {
        return String::new();
    }
    let mut lines = Vec::new();
    for raw_line in raw.lines() {
        let mut line = raw_line.trim().to_string();
        if line.is_empty() {
            if lines.last().is_some_and(|l: &String| !l.is_empty()) {
                lines.push(String::new());
            }
            continue;
        }
        // Strip leading markdown heading hashes (`### Heading` -> `Heading`).
        if line.starts_with('#') {
            line = line.trim_start_matches('#').trim().to_string();
        }
        // Strip simple inline HTML tags (`<br>`, `<b>`, etc.).
        line = strip_simple_html_tags(&line);
        // Convert markdown links `[text](url)` -> `text`.
        line = flatten_markdown_links(&line);
        // Remove bold/code backticks for crisp plain text.
        line = line.replace("**", "").replace("__", "").replace('`', "");
        let cleaned: String = line
            .chars()
            .filter(|c| !c.is_control() || *c == '\t')
            .collect();
        let trimmed = cleaned.trim();
        if !trimmed.is_empty() {
            lines.push(trimmed.to_string());
        }
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    let joined = lines.join("\n");
    if joined.chars().count() <= max_chars {
        return joined;
    }
    let budget = max_chars.saturating_sub(3);
    let mut truncated: String = joined.chars().take(budget).collect();
    truncated = truncated.trim_end().to_string();
    truncated.push_str("...");
    truncated
}

fn strip_simple_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && i + 1 < bytes.len()
            && (bytes[i + 1].is_ascii_alphabetic() || matches!(bytes[i + 1], b'/' | b'!'))
        {
            if let Some(rel_end) = bytes[i + 1..].iter().position(|&b| b == b'>' || b == b'<') {
                if bytes[i + 1 + rel_end] == b'>' {
                    i = i + 2 + rel_end;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn flatten_markdown_links(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(open_b) = rest.find('[') {
        out.push_str(&rest[..open_b]);
        let after_b = &rest[open_b + 1..];
        if let Some(close_b) = after_b.find("](") {
            let label = &after_b[..close_b];
            let after_paren = &after_b[close_b + 2..];
            if let Some(close_p) = after_paren.find(')') {
                out.push_str(label);
                rest = &after_paren[close_p + 1..];
                continue;
            }
        }
        out.push('[');
        rest = after_b;
    }
    out.push_str(rest);
    out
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
#[cfg(test)]
pub fn stream_and_verify_pe(
    reader: impl Read,
    dst_path: &Path,
    expected_len: Option<u64>,
) -> Result<u64, String> {
    let cancel = AtomicBool::new(false);
    stream_and_verify_pe_inner(reader, dst_path, expected_len, None, false, &cancel, |_, _| {})
}

pub fn stream_and_verify_pe_with_options(
    reader: impl Read,
    dst_path: &Path,
    expected_len: Option<u64>,
    expected_sha256: Option<&str>,
    cancel: &AtomicBool,
    on_progress: impl FnMut(u64, Option<u64>),
) -> Result<u64, String> {
    stream_and_verify_pe_inner(
        reader,
        dst_path,
        expected_len,
        expected_sha256,
        true,
        cancel,
        on_progress,
    )
}

fn stream_and_verify_pe_inner(
    reader: impl Read,
    dst_path: &Path,
    expected_len: Option<u64>,
    expected_sha256: Option<&str>,
    require_sha256: bool,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(u64, Option<u64>),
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
    let mut last_reported: u64 = 0;
    let mut dos_header = [0u8; DOS_HEADER_BYTES];
    let mut dos_len = 0usize;
    let mut hasher = Sha256Hasher::new();

    let result = (|| -> Result<u64, String> {
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("İndirme kullanıcı tarafından iptal edildi.".to_string());
            }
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
                    hasher.update(&buf[..n]);
                    out_file
                        .write_all(&buf[..n])
                        .map_err(|e| format!("İndirme yazma hatası: {e}"))?;
                    if total_written.saturating_sub(last_reported) >= PROGRESS_THROTTLE_BYTES {
                        last_reported = total_written;
                        on_progress(total_written, expected_len);
                    }
                }
                Err(e) => return Err(format!("İndirme kesildi: {e}")),
            }
        }

        if total_written != last_reported {
            on_progress(total_written, expected_len);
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

        if let Some(expected) = expected_sha256.map(str::trim).filter(|s| !s.is_empty()) {
            let actual = hasher.finalize_hex();
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(format!(
                    "Güvenlik reddi: SHA-256 doğrulaması başarısız (beklenen {expected}, hesaplanan {actual})."
                ));
            }
        } else if require_sha256 {
            return Err(
                "Güvenlik reddi: SHA-256 doğrulama özeti eksik; otomatik kurulum iptal edildi. Lütfen sürümü tarayıcıdan indirip elle kurun."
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
        .proxy(ureq::Proxy::try_from_env())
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
        .proxy(ureq::Proxy::try_from_env())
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
    let portable_name = portable_asset_name().to_string();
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

    let expected_sha256 = asset_name.as_deref().and_then(|name| {
        let sums_url = format!(
            "https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/releases/download/{tag_name}/SHA256SUMS.txt"
        );
        fetch_expected_sha256(&agent, &sums_url, &ua, name)
    });

    let release_notes = fetch_release_notes(&agent, &tag_name, &ua);

    UpdateEvent::Available(ReleaseInfo {
        version,
        tag_name,
        html_url: final_url,
        download_url,
        asset_name,
        is_setup_installer,
        release_notes,
        expected_sha256,
    })
}

fn fetch_release_notes(agent: &ureq::Agent, tag_name: &str, ua: &str) -> String {
    let api_url = format!(
        "https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/releases/tags/{tag_name}"
    );
    if !is_trusted_release_api_url(&api_url) {
        return String::new();
    }
    let Ok(mut resp) = agent
        .get(&api_url)
        .header("User-Agent", ua)
        .header("Accept", "application/vnd.github+json")
        .call()
    else {
        return String::new();
    };
    if !resp.status().is_success() {
        return String::new();
    }
    let Ok(raw) = resp
        .body_mut()
        .with_config()
        .limit(MAX_RELEASE_API_BYTES)
        .lossy_utf8(true)
        .read_to_string()
    else {
        return String::new();
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return String::new();
    };
    json.get("body")
        .and_then(serde_json::Value::as_str)
        .map(|body| sanitize_release_notes(body, MAX_RELEASE_NOTES_CHARS))
        .unwrap_or_default()
}

fn fetch_expected_sha256(
    agent: &ureq::Agent,
    sums_url: &str,
    ua: &str,
    asset_name: &str,
) -> Option<String> {
    let (mut resp, final_url) = call_with_validated_redirects(
        agent,
        false,
        sums_url,
        ua,
        false,
        true,
        is_trusted_download_url,
    )
    .ok()?;
    if !is_trusted_download_url(&final_url) || !resp.status().is_success() {
        return None;
    }
    let body = resp
        .body_mut()
        .with_config()
        .limit(MAX_SHA256SUMS_BYTES)
        .lossy_utf8(true)
        .read_to_string()
        .ok()?;
    parse_sha256sums(&body, asset_name)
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
        Ok((resp, _final_url)) => {
            let status = resp.status().as_u16();
            if resp.status().is_success() {
                return true;
            }
            if status == 403 || status == 405 {
                return range_get_asset_available(agent, url, ua);
            }
            false
        }
        Err(_) => range_get_asset_available(agent, url, ua),
    }
}

fn range_get_asset_available(agent: &ureq::Agent, initial_url: &str, ua: &str) -> bool {
    let mut current = initial_url.to_string();
    for hop in 0..=MAX_REDIRECT_HOPS {
        if !is_trusted_download_url(&current) {
            return false;
        }
        let Ok(resp) = agent
            .get(&current)
            .header("User-Agent", ua)
            .header("Range", "bytes=0-0")
            .header("Accept-Encoding", "identity")
            .call()
        else {
            return false;
        };
        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop >= MAX_REDIRECT_HOPS {
                return false;
            }
            let Some(loc) = resp.headers().get("location").and_then(|v| v.to_str().ok()) else {
                return false;
            };
            let Some(next_url) = resolve_redirect_url(&current, loc) else {
                return false;
            };
            if !is_trusted_download_url(&next_url) {
                return false;
            }
            current = next_url;
            continue;
        }
        return resp.status().is_success() || status == 206;
    }
    false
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
    download_and_apply_update_cancellable(
        download_url,
        is_setup_installer,
        None,
        owner_hwnd,
        Arc::new(AtomicBool::new(false)),
        tx,
        wake_ui,
    );
}

/// İptal edilebilir, ilerleme bildirimi ve isteğe bağlı SHA-256 doğrulamalı güncelleme indirme.
pub fn download_and_apply_update_cancellable(
    download_url: String,
    is_setup_installer: bool,
    expected_sha256: Option<String>,
    owner_hwnd: isize,
    cancel: Arc<AtomicBool>,
    tx: Sender<UpdateEvent>,
    wake_ui: Arc<dyn Fn() + Send + Sync>,
) {
    std::thread::spawn(move || {
        let tx_progress = tx.clone();
        let wake_progress = Arc::clone(&wake_ui);
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            download_and_install_worker(
                &download_url,
                is_setup_installer,
                expected_sha256.as_deref(),
                owner_hwnd,
                &cancel,
                move |bytes_received, total_bytes| {
                    let _ = tx_progress.send(UpdateEvent::DownloadProgress {
                        bytes_received,
                        total_bytes,
                    });
                    wake_progress();
                },
            )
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
    expected_sha256: Option<&str>,
    owner_hwnd: isize,
    cancel: &AtomicBool,
    on_progress: impl FnMut(u64, Option<u64>),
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
    let Some(expected_sha256) = expected_sha256.map(str::trim).filter(|s| !s.is_empty()) else {
        return UpdateEvent::DownloadError(
            "Güvenlik reddi: SHA-256 doğrulama özeti eksik; otomatik indirme iptal edildi. Lütfen sürümü tarayıcıdan indirip elle kurun."
                .to_string(),
        );
    };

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
        if let Err(e) = stream_and_verify_pe_with_options(
            reader,
            &setup_path,
            expected_len,
            Some(expected_sha256),
            cancel,
            on_progress,
        ) {
            return UpdateEvent::DownloadError(e);
        }

        let authenticode_signed = match verify_authenticode_signature(&setup_path) {
            AuthenticodeStatus::SignedValid => true,
            AuthenticodeStatus::UnsignedCommunity => false,
            AuthenticodeStatus::Invalid(reason) => {
                let _ = std::fs::remove_file(&setup_path);
                return UpdateEvent::DownloadError(format!(
                    "Güvenlik reddi: Kurulum dosyasının Authenticode dijital imzası geçersiz ({reason})."
                ));
            }
        };

        return match launch_elevated_setup(&setup_path, owner_hwnd) {
            Ok(()) => UpdateEvent::InstallerLaunched {
                authenticode_signed,
            },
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
    if let Err(e) = stream_and_verify_pe_with_options(
        reader,
        &new_path,
        expected_len,
        Some(expected_sha256),
        cancel,
        on_progress,
    ) {
        return UpdateEvent::DownloadError(e);
    }

    let authenticode_signed = match verify_authenticode_signature(&new_path) {
        AuthenticodeStatus::SignedValid => true,
        AuthenticodeStatus::UnsignedCommunity => false,
        AuthenticodeStatus::Invalid(reason) => {
            let _ = std::fs::remove_file(&new_path);
            return UpdateEvent::DownloadError(format!(
                "Güvenlik reddi: İndirilen çalıştırılabilir dosyanın Authenticode dijital imzası geçersiz ({reason})."
            ));
        }
    };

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

    UpdateEvent::DownloadFinished {
        path: exe_path,
        authenticode_signed,
    }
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

    let per_user = is_per_user_install();
    let (verb, params) = if per_user {
        (w!("open"), w!("/CURRENTUSER /SILENT /CLOSEAPPLICATIONS"))
    } else {
        (w!("runas"), w!("/ALLUSERS /SILENT /CLOSEAPPLICATIONS"))
    };

    let file_w = HSTRING::from(path_str.as_ref());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        hwnd: HWND(owner_hwnd as *mut _),
        lpVerb: verb,
        lpFile: PCWSTR(file_w.as_ptr()),
        lpParameters: params,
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
    let scope_flag = if is_per_user_install() {
        "/CURRENTUSER"
    } else {
        "/ALLUSERS"
    };
    std::process::Command::new(setup_path)
        .args([scope_flag, "/SILENT", "/CLOSEAPPLICATIONS"])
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

    #[test]
    fn sha256_matches_nist_vectors_and_enforces_checksum_fail_closed() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );

        let sums = "\
# Release checksums
BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD  AnvilBrowser-Setup-v1.0.0.exe
248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1 *./AnvilBrowser-windows-x86_64.exe
";
        assert_eq!(
            parse_sha256sums(sums, "AnvilBrowser-Setup-v1.0.0.exe").as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert_eq!(
            parse_sha256sums(sums, "AnvilBrowser-windows-x86_64.exe").as_deref(),
            Some("248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1")
        );
        assert_eq!(parse_sha256sums(sums, "AnvilBrowser-Setup-v1.0.0.exe.sig"), None);

        let valid_len = (MIN_VALID_PE_BYTES as usize) + 1024;
        let valid = synthetic_pe(valid_len);
        let expected = sha256_hex(&valid);
        let cancel = AtomicBool::new(false);
        let mut progress_hits = 0usize;
        let ok_path = temp_test_path("sha_ok");
        stream_and_verify_pe_with_options(
            valid.as_slice(),
            &ok_path,
            Some(valid_len as u64),
            Some(&expected),
            &cancel,
            |_, _| progress_hits += 1,
        )
        .expect("matching SHA-256 must pass");
        assert!(ok_path.exists());
        assert!(progress_hits >= 1);
        let _ = std::fs::remove_file(&ok_path);

        let bad_sha_path = temp_test_path("sha_bad");
        let err = stream_and_verify_pe_with_options(
            valid.as_slice(),
            &bad_sha_path,
            Some(valid_len as u64),
            Some("0000000000000000000000000000000000000000000000000000000000000000"),
            &cancel,
            |_, _| {},
        )
        .expect_err("mismatched SHA-256 must fail closed");
        assert!(err.contains("SHA-256"));
        assert!(!bad_sha_path.exists());

        let missing_sha_path = temp_test_path("sha_missing");
        let missing_err = stream_and_verify_pe_with_options(
            valid.as_slice(),
            &missing_sha_path,
            Some(valid_len as u64),
            None,
            &cancel,
            |_, _| {},
        )
        .expect_err("missing SHA-256 must fail closed");
        assert!(missing_err.contains("SHA-256"));
        assert!(!missing_sha_path.exists());

        let pre_cancelled = AtomicBool::new(true);
        let cancel_path = temp_test_path("sha_cancel");
        let cancel_err = stream_and_verify_pe_with_options(
            valid.as_slice(),
            &cancel_path,
            None,
            Some(&expected),
            &pre_cancelled,
            |_, _| {},
        )
        .expect_err("cancelled download must abort");
        assert!(cancel_err.contains("iptal"));
        assert!(!cancel_path.exists());

        assert!(should_run_silent_check(0, 100));
        assert!(!should_run_silent_check(1_000, 1_000 + 12 * 3600 - 1));
        assert!(should_run_silent_check(1_000, 1_000 + 12 * 3600));
    }

    #[test]
    fn wave2_per_user_scope_authenticode_and_release_notes_sanitization() {
        let pf = [
            Some(PathBuf::from(r"C:\Program Files")),
            Some(PathBuf::from(r"C:\Program Files (x86)")),
        ];
        let local = Path::new(r"C:\Users\Ali\AppData\Local");
        assert!(is_per_user_install_path(
            Path::new(r"C:\Users\Ali\AppData\Local\Programs\AnvilBrowser\AnvilBrowser.exe"),
            Some(local),
            &pf,
            false,
            false,
        ));
        assert!(!is_per_user_install_path(
            Path::new(r"C:\Program Files\AnvilBrowser\AnvilBrowser.exe"),
            Some(local),
            &pf,
            true,
            false,
        ));
        assert!(is_per_user_install_path(
            Path::new(r"D:\Apps\AnvilBrowser\AnvilBrowser.exe"),
            Some(local),
            &pf,
            true,
            false,
        ));
        assert!(!is_per_user_install_path(
            Path::new(r"D:\Apps\AnvilBrowser\AnvilBrowser.exe"),
            Some(local),
            &pf,
            true,
            true,
        ));

        // Unsigned synthetic PE returns UnsignedCommunity (not Invalid).
        let valid_len = (MIN_VALID_PE_BYTES as usize) + 1024;
        let unsigned = synthetic_pe(valid_len);
        let unsigned_path = temp_test_path("unsigned_pe");
        std::fs::write(&unsigned_path, &unsigned).unwrap();
        assert_eq!(
            verify_authenticode_signature(&unsigned_path),
            AuthenticodeStatus::UnsignedCommunity
        );
        let _ = std::fs::remove_file(&unsigned_path);

        // Trusted release API URL validation.
        assert!(is_trusted_release_api_url(
            "https://api.github.com/repos/mertdmrc8/AnvilBrowser/releases/tags/v0.7.0"
        ));
        assert!(!is_trusted_release_api_url(
            "https://api.github.com/repos/other/repo/releases/tags/v0.7.0"
        ));
        assert!(!is_trusted_release_api_url(
            "https://evil.example/repos/mertdmrc8/AnvilBrowser/releases/tags/v0.7.0"
        ));
        assert!(!is_trusted_release_api_url(
            "https://api.github.com/repos/mertdmrc8/AnvilBrowser/releases/tags/v0.7.0/extra"
        ));

        // Release notes sanitizer strips markdown & HTML, preserves comparisons like "< 10ms", and enforces char cap.
        let raw_md = "## Yenilikler\n- **Hız** iyileştirmesi (latency < 10ms) [detay](https://example.com)\n- `adblock` & <b>güvenlik</b>\n";
        let sanitized = sanitize_release_notes(raw_md, 1200);
        assert!(sanitized.contains("Yenilikler"));
        assert!(sanitized.contains("latency < 10ms"));
        assert!(sanitized.contains("Hız iyileştirmesi (latency < 10ms) detay"));
        assert!(!sanitized.contains("https://example.com"));
        assert!(!sanitized.contains("<b>"));
        let clipped = sanitize_release_notes(&"a".repeat(2000), 120);
        assert!(clipped.chars().count() <= 120);
        assert!(clipped.ends_with("..."));
    }

    #[test]
    fn download_worker_rejects_missing_sha256_before_network() {
        let url = "https://github.com/mertdmrc8/AnvilBrowser/releases/download/v9.9.9/AnvilBrowser-Setup-v9.9.9.exe";
        let cancel = AtomicBool::new(false);
        for missing in [None, Some(""), Some("   \t\n ")] {
            let mut progress_called = false;
            let ev = download_and_install_worker(url, true, missing, 0, &cancel, |_, _| {
                progress_called = true;
            });
            assert!(!progress_called, "must fail fast before any download");
            match ev {
                UpdateEvent::DownloadError(msg) => {
                    assert!(
                        msg.contains("SHA-256"),
                        "expected SHA-256 error, got: {msg}"
                    );
                    assert!(
                        !msg.contains("Bağlantı hatası"),
                        "must not reach network layer: {msg}"
                    );
                }
                other => panic!("expected DownloadError, got {other:?}"),
            }
        }
    }
}
