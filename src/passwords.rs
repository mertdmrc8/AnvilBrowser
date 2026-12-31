use std::path::PathBuf;

use url::Url;

const MAX_IMPORT_ROWS: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedCredential {
    pub site_name: String,
    pub url: String,
    pub host: String,
    pub username: String,
    pub password: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedPasswordRecord {
    pub id: i64,
    pub site_name: String,
    pub url: String,
    pub host: String,
    pub username: String,
    pub password_blob: Vec<u8>,
    pub note: String,
    pub updated_at: i64,
}

pub(crate) fn is_loopback_host(host: &str) -> bool {
    let trimmed = host.trim_end_matches('.').to_ascii_lowercase();
    if trimmed == "localhost" {
        return true;
    }
    let bare = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(&trimmed);
    bare.parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

/// Normalizes a credential or page URL to its lowercase exact host (stripping a single leading
/// `www.` only when the remainder still contains a `.`). Preserves non-default `:port` for ALL
/// hosts so `intranet.corp:8443` and `intranet.corp` never collide, and preserves explicit or
/// scheme-default `:port` for loopback hosts (`localhost`, `127.0.0.0/8`, `::1`, `[::1]`).
/// Returns `None` for invalid or non-HTTP(S) URLs.
pub fn normalize_credential_host(raw_url: &str) -> Option<String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return None;
    }

    let has_scheme = trimmed
        .find("://")
        .is_some_and(|pos| !trimmed[..pos].contains(['/', '?', '#']));
    let parsed = if has_scheme {
        Url::parse(trimmed).ok()?
    } else {
        if let Ok(direct) = Url::parse(trimmed) {
            if matches!(
                direct.scheme(),
                "javascript"
                    | "data"
                    | "file"
                    | "about"
                    | "mailto"
                    | "blob"
                    | "chrome"
                    | "edge"
                    | "anvil"
                    | "android"
            ) {
                return None;
            }
        }
        Url::parse(&format!("https://{trimmed}")).ok()?
    };

    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }

    let normalized = if let Some(rest) = host.strip_prefix("www.") {
        if rest.contains('.') {
            rest
        } else {
            &host
        }
    } else {
        &host
    };

    if normalized.is_empty() {
        None
    } else if is_loopback_host(normalized) {
        if let Some(port) = parsed.port_or_known_default() {
            Some(format!("{normalized}:{port}"))
        } else {
            Some(normalized.to_string())
        }
    } else if let Some(port) = parsed.port() {
        Some(format!("{normalized}:{port}"))
    } else {
        Some(normalized.to_string())
    }
}

/// Exports credential tuples `(name, url, username, password, note)` as RFC 4180 CSV with
/// standard Chrome header `name,url,username,password,note`.
pub fn export_credentials_csv(rows: &[(String, String, String, String, String)]) -> String {
    let mut out = String::from("name,url,username,password,note\r\n");
    for (name, url, username, password, note) in rows {
        push_csv_field(&mut out, name);
        out.push(',');
        push_csv_field(&mut out, url);
        out.push(',');
        push_csv_field(&mut out, username);
        out.push(',');
        push_csv_field(&mut out, password);
        out.push(',');
        push_csv_field(&mut out, note);
        out.push_str("\r\n");
    }
    out
}

fn push_csv_field(out: &mut String, field: &str) {
    if field.contains([',', '"', '\r', '\n']) {
        out.push('"');
        for ch in field.chars() {
            if ch == '"' {
                out.push('"');
            }
            out.push(ch);
        }
        out.push('"');
    } else {
        out.push_str(field);
    }
}

/// Parses a Google / Chrome password export CSV (`name,url,username,password,note`) using a full
/// RFC 4180 state machine. Also tolerates common Firefox / Turkish header aliases while giving
/// Chrome's exact column names priority.
pub fn parse_google_chrome_csv(content: &str) -> Result<Vec<ImportedCredential>, String> {
    let stripped = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut records = parse_csv_records(stripped);
    let Some(header_pos) = records
        .iter()
        .position(|row| row.iter().any(|cell| !cell.trim().is_empty()))
    else {
        return Err("CSV dosyası boş veya başlık satırı içermiyor.".to_string());
    };

    let header_row = records.remove(header_pos);
    let headers: Vec<String> = header_row
        .iter()
        .map(|h| {
            crate::storage::fold_tr_unicode(h.strip_prefix('\u{feff}').unwrap_or(h).trim())
        })
        .collect();

    let url_col = find_column(
        &headers,
        "url",
        &["origin", "website", "login_uri", "adres"],
    );
    let password_col = find_column(
        &headers,
        "password",
        &["pass", "login_password", "şifre", "sifre", "parola"],
    );
    if url_col.is_none() || password_col.is_none() {
        return Err(
            "CSV başlık satırında en az 'url' ve 'password' sütunları bulunmalıdır.".to_string(),
        );
    }
    let url_idx = url_col.expect("checked above");
    let password_idx = password_col.expect("checked above");
    let name_col = find_column(
        &headers,
        "name",
        &["title", "site", "site_name", "başlık", "başlik", "baslik", "ad"],
    );
    let user_col = find_column(
        &headers,
        "username",
        &[
            "user",
            "email",
            "login_username",
            "kullanıcı",
            "kullanıcı adı",
            "kullanici",
            "kullanici adi",
            "kullanici_adi",
        ],
    );
    let note_col = find_column(&headers, "note", &["notes", "comment", "not", "notlar"]);

    let mut out = Vec::new();
    for row in records.into_iter().skip(header_pos) {
        if out.len() >= MAX_IMPORT_ROWS {
            break;
        }
        let raw_url = row.get(url_idx).map(|s| s.trim()).unwrap_or("");
        let password = row.get(password_idx).map(|s| s.as_str()).unwrap_or("");
        if raw_url.is_empty() || password.is_empty() {
            continue;
        }
        let Some(host) = normalize_credential_host(raw_url) else {
            continue;
        };
        let normalized_url = if raw_url.contains("://") {
            raw_url.to_string()
        } else {
            format!("https://{raw_url}")
        };
        let raw_name = name_col
            .and_then(|idx| row.get(idx))
            .map(|s| s.trim())
            .unwrap_or("");
        let site_name = if raw_name.is_empty() {
            host.clone()
        } else {
            raw_name.to_string()
        };
        let username = user_col
            .and_then(|idx| row.get(idx))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let note = note_col
            .and_then(|idx| row.get(idx))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();

        out.push(ImportedCredential {
            site_name,
            url: normalized_url,
            host,
            username,
            password: password.to_string(),
            note,
        });
    }

    Ok(out)
}

fn find_column(headers: &[String], exact: &str, aliases: &[&str]) -> Option<usize> {
    if let Some(pos) = headers.iter().position(|h| h == exact) {
        return Some(pos);
    }
    headers
        .iter()
        .position(|h| aliases.iter().any(|alias| h == alias))
}

fn parse_csv_records(input: &str) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut chars = input.chars().peekable();
    let mut in_quotes = false;
    let mut field_started = false;

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
            continue;
        }

        match ch {
            '"' if !field_started && field.is_empty() => {
                in_quotes = true;
                field_started = true;
            }
            ',' => {
                row.push(std::mem::take(&mut field));
                field_started = false;
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                row.push(std::mem::take(&mut field));
                field_started = false;
                if !(row.len() == 1 && row[0].is_empty()) {
                    records.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                }
            }
            '\n' => {
                row.push(std::mem::take(&mut field));
                field_started = false;
                if !(row.len() == 1 && row[0].is_empty()) {
                    records.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                }
            }
            _ => {
                field.push(ch);
                field_started = true;
            }
        }
    }

    if field_started || !field.is_empty() || !row.is_empty() {
        row.push(field);
        if !(row.len() == 1 && row[0].is_empty()) {
            records.push(row);
        }
    }

    records
}

pub(crate) fn zeroize_bytes(buf: &mut [u8]) {
    for byte in buf.iter_mut() {
        unsafe {
            std::ptr::write_volatile(byte, 0);
        }
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

#[cfg(windows)]
mod dpapi {
    use std::ffi::c_void;

    use super::zeroize_bytes;

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;
    const VAULT_ENTROPY: &[u8] = b"AnvilBrowser.Vault.v1";

    #[repr(C)]
    struct DATA_BLOB {
        cb_data: u32,
        pb_data: *mut u8,
    }

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            p_data_in: *const DATA_BLOB,
            sz_data_descr: *const u16,
            p_optional_entropy: *const DATA_BLOB,
            pv_reserved: *mut c_void,
            p_prompt_struct: *mut c_void,
            dw_flags: u32,
            p_data_out: *mut DATA_BLOB,
        ) -> i32;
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

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(hmem: *mut c_void) -> *mut c_void;
    }

    struct LocalBlobGuard {
        blob: DATA_BLOB,
        zeroize_on_drop: bool,
    }

    impl Drop for LocalBlobGuard {
        fn drop(&mut self) {
            if !self.blob.pb_data.is_null() {
                if self.zeroize_on_drop && self.blob.cb_data > 0 {
                    let slice = unsafe {
                        std::slice::from_raw_parts_mut(
                            self.blob.pb_data,
                            self.blob.cb_data as usize,
                        )
                    };
                    zeroize_bytes(slice);
                }
                unsafe {
                    LocalFree(self.blob.pb_data as *mut c_void);
                }
                self.blob.pb_data = std::ptr::null_mut();
                self.blob.cb_data = 0;
            }
        }
    }

    pub fn encrypt(plaintext: &str) -> Result<Vec<u8>, String> {
        let mut input_bytes = plaintext.as_bytes().to_vec();
        let res = (|| {
            let cb_data = u32::try_from(input_bytes.len())
                .map_err(|_| "Şifre verisi boyut sınırını aşıyor.".to_string())?;
            let in_blob = DATA_BLOB {
                cb_data,
                pb_data: input_bytes.as_mut_ptr(),
            };
            let entropy = DATA_BLOB {
                cb_data: VAULT_ENTROPY.len() as u32,
                pb_data: VAULT_ENTROPY.as_ptr() as *mut u8,
            };
            let mut out_blob = DATA_BLOB {
                cb_data: 0,
                pb_data: std::ptr::null_mut(),
            };
            let ok = unsafe {
                CryptProtectData(
                    &in_blob,
                    std::ptr::null(),
                    &entropy,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut out_blob,
                )
            };
            if ok == 0 {
                return Err("DPAPI şifreleme başarısız oldu.".to_string());
            }
            let guard = LocalBlobGuard {
                blob: out_blob,
                zeroize_on_drop: false,
            };
            let out = if guard.blob.pb_data.is_null() || guard.blob.cb_data == 0 {
                Vec::new()
            } else {
                unsafe {
                    std::slice::from_raw_parts(guard.blob.pb_data, guard.blob.cb_data as usize)
                }
                .to_vec()
            };
            Ok(out)
        })();
        zeroize_bytes(&mut input_bytes);
        res
    }

    pub fn decrypt(ciphertext: &[u8]) -> Result<String, String> {
        if ciphertext.is_empty() {
            return Err("Şifreli parola verisi boş.".to_string());
        }
        let cb_data = u32::try_from(ciphertext.len())
            .map_err(|_| "Şifreli parola verisi boyut sınırını aşıyor.".to_string())?;
        let in_blob = DATA_BLOB {
            cb_data,
            pb_data: ciphertext.as_ptr() as *mut u8,
        };
        let entropy = DATA_BLOB {
            cb_data: VAULT_ENTROPY.len() as u32,
            pb_data: VAULT_ENTROPY.as_ptr() as *mut u8,
        };
        let mut out_blob = DATA_BLOB {
            cb_data: 0,
            pb_data: std::ptr::null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &in_blob,
                std::ptr::null_mut(),
                &entropy,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 {
            return Err("DPAPI şifre çözme başarısız oldu.".to_string());
        }
        let guard = LocalBlobGuard {
            blob: out_blob,
            zeroize_on_drop: true,
        };
        let mut plain = if guard.blob.pb_data.is_null() || guard.blob.cb_data == 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(guard.blob.pb_data, guard.blob.cb_data as usize) }
                .to_vec()
        };
        match String::from_utf8(plain) {
            Ok(s) => Ok(s),
            Err(err) => {
                plain = err.into_bytes();
                zeroize_bytes(&mut plain);
                Err("Çözülen parola geçerli UTF-8 değil.".to_string())
            }
        }
    }
}

#[cfg(not(windows))]
mod dpapi {
    #[cfg(test)]
    const PREFIX: &[u8] = b"anvil-fallback-v1:";
    #[cfg(test)]
    const MASK: u8 = 0x5A;

    #[cfg(test)]
    pub fn encrypt(plaintext: &str) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(PREFIX.len() + plaintext.len());
        out.extend_from_slice(PREFIX);
        for &b in plaintext.as_bytes() {
            out.push(b ^ MASK);
        }
        Ok(out)
    }

    #[cfg(test)]
    pub fn decrypt(ciphertext: &[u8]) -> Result<String, String> {
        let body = ciphertext
            .strip_prefix(PREFIX)
            .ok_or_else(|| "Geçersiz parola blob biçimi.".to_string())?;
        let plain: Vec<u8> = body.iter().map(|&b| b ^ MASK).collect();
        String::from_utf8(plain).map_err(|_| "Çözülen parola geçerli UTF-8 değil.".to_string())
    }

    #[cfg(not(test))]
    pub fn encrypt(_plaintext: &str) -> Result<Vec<u8>, String> {
        Err("Şifre kasası yalnızca Windows DPAPI ile desteklenir.".to_string())
    }

    #[cfg(not(test))]
    pub fn decrypt(_ciphertext: &[u8]) -> Result<String, String> {
        Err("Şifre kasası yalnızca Windows DPAPI ile desteklenir.".to_string())
    }
}

/// Splits a credential username/domain pair returned by `CredUnPackAuthenticationBufferW`.
///
/// When `raw_domain` is empty and `raw_user` is in `DOMAIN\User` form (e.g.
/// `DESKTOP-FQ9IQ18\Bilgi_Islem_2`), splits on `\` into `("Bilgi_Islem_2", Some("DESKTOP-FQ9IQ18"))`.
/// Leaves UPN usernames (`user@domain.com`) with `domain = None` as required by `LogonUserW`.
pub(crate) fn split_domain_and_username(raw_user: &str, raw_domain: &str) -> (String, Option<String>) {
    let user_trim = raw_user.trim();
    let domain_trim = raw_domain.trim();
    if !domain_trim.is_empty() {
        return (user_trim.to_string(), Some(domain_trim.to_string()));
    }
    if let Some((dom, usr)) = user_trim.split_once('\\') {
        if !usr.is_empty() {
            if !dom.is_empty() {
                return (usr.to_string(), Some(dom.to_string()));
            }
            return (usr.to_string(), None);
        }
    }
    (user_trim.to_string(), None)
}

#[cfg(windows)]
mod os_auth {
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{HMODULE, HWND};
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        EnableWindow, IsWindowEnabled, SetActiveWindow,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, IsWindow, MsgWaitForMultipleObjects, PeekMessageW, PostQuitMessage,
        TranslateMessage, MSG, PM_REMOVE, QS_ALLINPUT, WM_QUIT,
    };
    use windows_core::{s, w};

    use super::{split_domain_and_username, zeroize_bytes};

    const ERROR_SUCCESS: u32 = 0;
    const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
    const ERROR_CANCELLED: u32 = 1223;
    const ERROR_LOGON_FAILURE: u32 = 1326;
    const ERROR_LOGON_TYPE_NOT_GRANTED: u32 = 1385;

    const CREDUIWIN_ENUMERATE_CURRENT_USER: u32 = 0x0000_0200;
    const LOGON32_LOGON_INTERACTIVE: u32 = 2;
    const LOGON32_LOGON_NETWORK: u32 = 3;
    const LOGON32_PROVIDER_DEFAULT: u32 = 0;
    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_USER_INFO_CLASS: u32 = 1;
    const MAX_UNPACK_CHARS: u32 = 4096;
    const MAX_TOKEN_INFO_BYTES: u32 = 64 * 1024;
    const MAX_AUTH_ATTEMPTS: u32 = 3;

    const S_OK: i32 = 0;
    const S_FALSE: i32 = 1;
    const RO_INIT_SINGLETHREADED: u32 = 0;
    const E_NOINTERFACE: i32 = -2147467262_i32; // 0x80004002
    const E_FAIL: i32 = -2147467259_i32; // 0x80004005
    const E_POINTER: i32 = -2147467261_i32; // 0x80004003
    const HRESULT_CANCELLED: i32 = -2147023673_i32; // HRESULT_FROM_WIN32(ERROR_CANCELLED)
    const HRESULT_TIMEOUT: i32 = -2147023436_i32; // HRESULT_FROM_WIN32(ERROR_TIMEOUT)

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    // IUserConsentVerifierStatics: {AF4F3F91-564C-4DDC-B8B5-973447627C65}
    const IID_IUSER_CONSENT_VERIFIER_STATICS: Guid = Guid {
        data1: 0xAF4F_3F91,
        data2: 0x564C,
        data3: 0x4DDC,
        data4: [0xB8, 0xB5, 0x97, 0x34, 0x47, 0x62, 0x7C, 0x65],
    };

    // IUserConsentVerifierInterop: {39E050C3-4E74-441A-8DC0-B81104DF949C}
    const IID_IUSER_CONSENT_VERIFIER_INTEROP: Guid = Guid {
        data1: 0x39E0_50C3,
        data2: 0x4E74,
        data3: 0x441A,
        data4: [0x8D, 0xC0, 0xB8, 0x11, 0x04, 0xDF, 0x94, 0x9C],
    };

    // IAsyncInfo: {00000036-0000-0000-C000-000000000046}
    const IID_IASYNC_INFO: Guid = Guid {
        data1: 0x0000_0036,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };

    // IAsyncOperation<Windows.Security.Credentials.UI.UserConsentVerificationResult>:
    // {FD596FFD-2318-558F-9DBE-D21DF43764A5}
    const IID_IASYNC_OP_VERIFICATION_RESULT: Guid = Guid {
        data1: 0xFD59_6FFD,
        data2: 0x2318,
        data3: 0x558F,
        data4: [0x9D, 0xBE, 0xD2, 0x1D, 0xF4, 0x37, 0x64, 0xA5],
    };

    #[cfg(target_pointer_width = "64")]
    #[repr(C)]
    struct HStringHeader {
        _align: [*mut c_void; 0],
        _reserved: [u8; 24],
    }

    #[cfg(target_pointer_width = "32")]
    #[repr(C)]
    struct HStringHeader {
        _align: [*mut c_void; 0],
        _reserved: [u8; 20],
    }

    impl HStringHeader {
        fn zeroed() -> Self {
            Self {
                _align: [],
                _reserved: [0; std::mem::size_of::<Self>()],
            }
        }
    }

    type FarProc = unsafe extern "system" fn() -> isize;
    type RawHString = *mut c_void;
    type FnRoInitialize = unsafe extern "system" fn(u32) -> i32;
    type FnRoUninitialize = unsafe extern "system" fn();
    type FnRoGetActivationFactory =
        unsafe extern "system" fn(RawHString, *const Guid, *mut *mut c_void) -> i32;
    type FnWindowsCreateStringReference =
        unsafe extern "system" fn(*const u16, u32, *mut HStringHeader, *mut RawHString) -> i32;

    struct ComBaseApi {
        ro_initialize: Option<FnRoInitialize>,
        ro_uninitialize: Option<FnRoUninitialize>,
        ro_get_activation_factory: FnRoGetActivationFactory,
        windows_create_string_reference: FnWindowsCreateStringReference,
    }

    impl ComBaseApi {
        unsafe fn load() -> Option<Self> {
            let module: HMODULE = GetModuleHandleW(w!("combase.dll"))
                .or_else(|_| LoadLibraryW(w!("combase.dll")))
                .ok()?;
            let ro_get = GetProcAddress(module, s!("RoGetActivationFactory"))?;
            let create_ref = GetProcAddress(module, s!("WindowsCreateStringReference"))?;
            let ro_init = GetProcAddress(module, s!("RoInitialize"))
                .map(|f| std::mem::transmute::<FarProc, FnRoInitialize>(f));
            let ro_uninit = GetProcAddress(module, s!("RoUninitialize"))
                .map(|f| std::mem::transmute::<FarProc, FnRoUninitialize>(f));
            Some(Self {
                ro_initialize: ro_init,
                ro_uninitialize: ro_uninit,
                ro_get_activation_factory: std::mem::transmute::<FarProc, FnRoGetActivationFactory>(
                    ro_get,
                ),
                windows_create_string_reference: std::mem::transmute::<
                    FarProc,
                    FnWindowsCreateStringReference,
                >(create_ref),
            })
        }
    }

    struct RoInitGuard {
        uninit: Option<FnRoUninitialize>,
    }

    impl Drop for RoInitGuard {
        fn drop(&mut self) {
            if let Some(f) = self.uninit.take() {
                unsafe {
                    f();
                }
            }
        }
    }

    struct ComPtr(*mut c_void);

    impl ComPtr {
        fn as_ptr(&self) -> *mut c_void {
            self.0
        }

        unsafe fn query_interface(&self, iid: &Guid) -> Result<ComPtr, i32> {
            if self.0.is_null() {
                return Err(E_POINTER);
            }
            let vtbl = *(self.0 as *const *const *const c_void);
            let qi: unsafe extern "system" fn(
                *mut c_void,
                *const Guid,
                *mut *mut c_void,
            ) -> i32 = std::mem::transmute(*vtbl);
            let mut out: *mut c_void = std::ptr::null_mut();
            let hr = qi(self.0, iid as *const Guid, &mut out);
            if hr >= 0 && !out.is_null() {
                Ok(ComPtr(out))
            } else {
                Err(if hr < 0 { hr } else { E_FAIL })
            }
        }
    }

    impl Drop for ComPtr {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let vtbl = *(self.0 as *const *const *const c_void);
                    let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                        std::mem::transmute(*vtbl.add(2));
                    let _ = release(self.0);
                }
                self.0 = std::ptr::null_mut();
            }
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(super) enum WinRtConsentOutcome {
        Verified,
        Denied,
        Unavailable,
        FallbackToCredUi,
    }

    pub(super) fn map_winrt_verification_result(res: Result<i32, i32>) -> WinRtConsentOutcome {
        // UserConsentVerificationResult:
        // 0 = Verified, 1 = DeviceNotPresent, 2 = NotConfiguredForUser,
        // 3 = DisabledByPolicy, 4 = DeviceBusy, 5 = RetriesExhausted, 6 = Canceled
        match res {
            Ok(0) => WinRtConsentOutcome::Verified,
            Ok(1..=3) => WinRtConsentOutcome::Unavailable,
            Ok(4) => WinRtConsentOutcome::FallbackToCredUi,
            Ok(_) | Err(_) => WinRtConsentOutcome::Denied,
        }
    }

    struct OwnerWindowDisableGuard {
        hwnd: HWND,
        reenable: bool,
    }

    impl OwnerWindowDisableGuard {
        unsafe fn new(owner_hwnd: isize) -> Self {
            if owner_hwnd == 0 {
                return Self {
                    hwnd: HWND(std::ptr::null_mut()),
                    reenable: false,
                };
            }
            let hwnd = HWND(owner_hwnd as *mut c_void);
            if !IsWindow(Some(hwnd)).as_bool() || !IsWindowEnabled(hwnd).as_bool() {
                return Self {
                    hwnd,
                    reenable: false,
                };
            }
            let _ = EnableWindow(hwnd, false);
            Self {
                hwnd,
                reenable: true,
            }
        }
    }

    impl Drop for OwnerWindowDisableGuard {
        fn drop(&mut self) {
            if self.reenable && !self.hwnd.0.is_null() {
                unsafe {
                    if IsWindow(Some(self.hwnd)).as_bool() {
                        let _ = EnableWindow(self.hwnd, true);
                        let _ = SetActiveWindow(self.hwnd);
                    }
                }
                self.reenable = false;
            }
        }
    }

    unsafe fn await_async_op_i32(
        async_op: &ComPtr,
        owner_hwnd: isize,
        timeout_ms: Option<u64>,
    ) -> Result<i32, i32> {
        let async_info = async_op.query_interface(&IID_IASYNC_INFO)?;
        let info_vtbl = *(async_info.as_ptr() as *const *const *const c_void);
        let get_status: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32 =
            std::mem::transmute(*info_vtbl.add(7));
        let get_error: unsafe extern "system" fn(*mut c_void, *mut i32) -> i32 =
            std::mem::transmute(*info_vtbl.add(8));
        let cancel: unsafe extern "system" fn(*mut c_void) -> i32 =
            std::mem::transmute(*info_vtbl.add(9));
        let close: unsafe extern "system" fn(*mut c_void) -> i32 =
            std::mem::transmute(*info_vtbl.add(10));

        let deadline = timeout_ms.map(|ms| Instant::now() + Duration::from_millis(ms));
        let mut status: u32 = 0; // AsyncStatus::Started
        let mut quit_code: Option<i32> = None;
        loop {
            let hr = get_status(async_info.as_ptr(), &mut status);
            if hr < 0 {
                let _ = close(async_info.as_ptr());
                return Err(hr);
            }
            if status != 0 {
                break;
            }
            if owner_hwnd != 0 && !IsWindow(Some(HWND(owner_hwnd as *mut c_void))).as_bool() {
                let _ = cancel(async_info.as_ptr());
                let _ = close(async_info.as_ptr());
                return Err(HRESULT_CANCELLED);
            }
            if deadline.is_some_and(|d| Instant::now() >= d) {
                let _ = cancel(async_info.as_ptr());
                let _ = close(async_info.as_ptr());
                return Err(HRESULT_TIMEOUT);
            }
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    quit_code = Some(msg.wParam.0 as i32);
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if let Some(code) = quit_code {
                let _ = cancel(async_info.as_ptr());
                let _ = close(async_info.as_ptr());
                PostQuitMessage(code);
                return Err(HRESULT_CANCELLED);
            }
            if owner_hwnd != 0 && !IsWindow(Some(HWND(owner_hwnd as *mut c_void))).as_bool() {
                let _ = cancel(async_info.as_ptr());
                let _ = close(async_info.as_ptr());
                return Err(HRESULT_CANCELLED);
            }
            let wait_ms = deadline
                .map(|d| d.saturating_duration_since(Instant::now()).as_millis().min(15) as u32)
                .unwrap_or(15);
            if wait_ms > 0 {
                let _ = MsgWaitForMultipleObjects(None, false, wait_ms, QS_ALLINPUT);
            }
        }

        if status != 1 {
            // 2 = Canceled, 3 = Error
            let mut err_hr = HRESULT_CANCELLED;
            if status == 3 {
                err_hr = E_FAIL;
                let _ = get_error(async_info.as_ptr(), &mut err_hr);
            }
            let _ = close(async_info.as_ptr());
            return Err(err_hr);
        }

        let op_vtbl = *(async_op.as_ptr() as *const *const *const c_void);
        let get_results: unsafe extern "system" fn(*mut c_void, *mut i32) -> i32 =
            std::mem::transmute(*op_vtbl.add(8));
        let mut result: i32 = -1;
        let hr = get_results(async_op.as_ptr(), &mut result);
        let _ = close(async_info.as_ptr());
        if hr >= 0 {
            Ok(result)
        } else {
            Err(hr)
        }
    }

    fn try_winrt_user_consent(owner_hwnd: isize, message: &str) -> WinRtConsentOutcome {
        unsafe {
            let Some(api) = ComBaseApi::load() else {
                return WinRtConsentOutcome::Unavailable;
            };
            let _ro_guard = if let Some(init_fn) = api.ro_initialize {
                let hr = init_fn(RO_INIT_SINGLETHREADED);
                if hr == S_OK || hr == S_FALSE {
                    RoInitGuard {
                        uninit: api.ro_uninitialize,
                    }
                } else {
                    RoInitGuard { uninit: None }
                }
            } else {
                RoInitGuard { uninit: None }
            };

            let class_w: Vec<u16> = "Windows.Security.Credentials.UI.UserConsentVerifier"
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let mut class_hdr = HStringHeader::zeroed();
            let mut class_hstr: RawHString = std::ptr::null_mut();
            let hr_cls = (api.windows_create_string_reference)(
                class_w.as_ptr(),
                (class_w.len() - 1) as u32,
                &mut class_hdr,
                &mut class_hstr,
            );
            if hr_cls < 0 {
                return WinRtConsentOutcome::Unavailable;
            }

            let mut factory_raw: *mut c_void = std::ptr::null_mut();
            let hr_fac = (api.ro_get_activation_factory)(
                class_hstr,
                &IID_IUSER_CONSENT_VERIFIER_STATICS,
                &mut factory_raw,
            );
            if hr_fac < 0 || factory_raw.is_null() {
                return WinRtConsentOutcome::Unavailable;
            }
            let statics = ComPtr(factory_raw);

            // IUserConsentVerifierStatics::CheckAvailabilityAsync (vtable slot 6)
            let statics_vtbl = *(statics.as_ptr() as *const *const *const c_void);
            let check_avail: unsafe extern "system" fn(
                *mut c_void,
                *mut *mut c_void,
            ) -> i32 = std::mem::transmute(*statics_vtbl.add(6));
            let mut avail_op_raw: *mut c_void = std::ptr::null_mut();
            let hr_avail = check_avail(statics.as_ptr(), &mut avail_op_raw);
            if hr_avail < 0 || avail_op_raw.is_null() {
                return WinRtConsentOutcome::Unavailable;
            }
            let avail_op = ComPtr(avail_op_raw);
            // UserConsentVerifierAvailability::Available == 0
            match await_async_op_i32(&avail_op, owner_hwnd, Some(5_000)) {
                Ok(0) => {}
                Err(hr) if hr == HRESULT_CANCELLED => return WinRtConsentOutcome::Denied,
                _ => return WinRtConsentOutcome::Unavailable,
            }

            let msg_w: Vec<u16> = message
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let mut msg_hdr = HStringHeader::zeroed();
            let mut msg_hstr: RawHString = std::ptr::null_mut();
            let hr_msg = (api.windows_create_string_reference)(
                msg_w.as_ptr(),
                (msg_w.len() - 1) as u32,
                &mut msg_hdr,
                &mut msg_hstr,
            );
            if hr_msg < 0 {
                return WinRtConsentOutcome::Unavailable;
            }

            let owner_valid =
                owner_hwnd != 0 && IsWindow(Some(HWND(owner_hwnd as *mut c_void))).as_bool();
            let mut req_op_raw: *mut c_void = std::ptr::null_mut();
            let mut fallback_unparented = !owner_valid;
            if owner_valid {
                match statics.query_interface(&IID_IUSER_CONSENT_VERIFIER_INTEROP) {
                    Ok(interop) => {
                        let interop_vtbl = *(interop.as_ptr() as *const *const *const c_void);
                        let req_for_wnd: unsafe extern "system" fn(
                            *mut c_void,
                            isize,
                            RawHString,
                            *const Guid,
                            *mut *mut c_void,
                        ) -> i32 = std::mem::transmute(*interop_vtbl.add(6));
                        let hr = req_for_wnd(
                            interop.as_ptr(),
                            owner_hwnd,
                            msg_hstr,
                            &IID_IASYNC_OP_VERIFICATION_RESULT,
                            &mut req_op_raw,
                        );
                        if hr == E_NOINTERFACE {
                            req_op_raw = std::ptr::null_mut();
                            fallback_unparented = true;
                        } else if hr < 0 || req_op_raw.is_null() {
                            return WinRtConsentOutcome::Unavailable;
                        }
                    }
                    Err(hr) if hr == E_NOINTERFACE => {
                        fallback_unparented = true;
                    }
                    Err(_) => return WinRtConsentOutcome::Unavailable,
                }
            }
            if fallback_unparented {
                let req_async: unsafe extern "system" fn(
                    *mut c_void,
                    RawHString,
                    *mut *mut c_void,
                ) -> i32 = std::mem::transmute(*statics_vtbl.add(7));
                let hr = req_async(statics.as_ptr(), msg_hstr, &mut req_op_raw);
                if hr < 0 || req_op_raw.is_null() {
                    return WinRtConsentOutcome::Unavailable;
                }
            }

            let req_op = ComPtr(req_op_raw);
            let _owner_disable_guard = OwnerWindowDisableGuard::new(owner_hwnd);
            map_winrt_verification_result(await_async_op_i32(&req_op, owner_hwnd, None))
        }
    }

    #[repr(C)]
    #[allow(clippy::upper_case_acronyms)]
    struct CREDUI_INFOW {
        cb_size: u32,
        hwnd_parent: isize,
        psz_message_text: *const u16,
        psz_caption_text: *const u16,
        hbm_banner: isize,
    }

    #[link(name = "credui")]
    extern "system" {
        fn CredUIPromptForWindowsCredentialsW(
            p_ui_info: *const CREDUI_INFOW,
            dw_auth_error: u32,
            pul_auth_package: *mut u32,
            pv_in_auth_buffer: *const c_void,
            ul_in_auth_buffer_size: u32,
            ppv_out_auth_buffer: *mut *mut c_void,
            pul_out_auth_buffer_size: *mut u32,
            pf_save: *mut i32,
            dw_flags: u32,
        ) -> u32;
        fn CredUnPackAuthenticationBufferW(
            dw_flags: u32,
            p_auth_buffer: *const c_void,
            cb_auth_buffer: u32,
            psz_user_name: *mut u16,
            pcch_max_user_name: *mut u32,
            psz_domain_name: *mut u16,
            pcch_max_domain_name: *mut u32,
            psz_password: *mut u16,
            pcch_max_password: *mut u32,
        ) -> i32;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn LogonUserW(
            lpsz_username: *const u16,
            lpsz_domain: *const u16,
            lpsz_password: *const u16,
            dw_logon_type: u32,
            dw_logon_provider: u32,
            ph_token: *mut isize,
        ) -> i32;
        fn OpenProcessToken(
            process_handle: isize,
            desired_access: u32,
            token_handle: *mut isize,
        ) -> i32;
        fn GetTokenInformation(
            token_handle: isize,
            token_information_class: u32,
            token_information: *mut c_void,
            token_information_length: u32,
            return_length: *mut u32,
        ) -> i32;
        fn EqualSid(p_sid1: *const c_void, p_sid2: *const c_void) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CloseHandle(h_object: isize) -> i32;
        fn GetCurrentProcess() -> isize;
        fn GetLastError() -> u32;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(pv: *mut c_void);
    }

    struct HandleGuard(isize);

    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if self.0 != 0 {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
                self.0 = 0;
            }
        }
    }

    struct AuthBufferGuard {
        ptr: *mut c_void,
        size: u32,
    }

    impl Drop for AuthBufferGuard {
        fn drop(&mut self) {
            if !self.ptr.is_null() {
                if self.size > 0 {
                    let slice = unsafe {
                        std::slice::from_raw_parts_mut(self.ptr as *mut u8, self.size as usize)
                    };
                    zeroize_bytes(slice);
                }
                unsafe {
                    CoTaskMemFree(self.ptr);
                }
                self.ptr = std::ptr::null_mut();
                self.size = 0;
            }
        }
    }

    fn zeroize_u16_buf(buf: &mut [u16]) {
        for u in buf.iter_mut() {
            unsafe {
                std::ptr::write_volatile(u, 0);
            }
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }

    fn get_token_user_buf(token: isize) -> Option<Vec<u8>> {
        if token == 0 {
            return None;
        }
        let mut needed: u32 = 0;
        let _ = unsafe {
            GetTokenInformation(
                token,
                TOKEN_USER_INFO_CLASS,
                std::ptr::null_mut(),
                0,
                &mut needed,
            )
        };
        if needed < std::mem::size_of::<*const c_void>() as u32 || needed > MAX_TOKEN_INFO_BYTES {
            return None;
        }
        let mut buf = vec![0u8; needed as usize];
        let mut written: u32 = 0;
        let ok = unsafe {
            GetTokenInformation(
                token,
                TOKEN_USER_INFO_CLASS,
                buf.as_mut_ptr() as *mut c_void,
                needed,
                &mut written,
            )
        };
        if ok == 0 || (written as usize) < std::mem::size_of::<*const c_void>() {
            return None;
        }
        Some(buf)
    }

    fn token_matches_current_user(logon_token: isize) -> bool {
        if logon_token == 0 {
            return false;
        }
        let mut current_token: isize = 0;
        let opened =
            unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut current_token) };
        if opened == 0 || current_token == 0 {
            return false;
        }
        let _cur_guard = HandleGuard(current_token);
        let Some(cur_buf) = get_token_user_buf(current_token) else {
            return false;
        };
        let Some(logon_buf) = get_token_user_buf(logon_token) else {
            return false;
        };
        // TOKEN_USER starts with SID_AND_ATTRIBUTES { Sid: PSID, Attributes: u32 }.
        let cur_sid = unsafe { std::ptr::read_unaligned(cur_buf.as_ptr() as *const *const c_void) };
        let logon_sid =
            unsafe { std::ptr::read_unaligned(logon_buf.as_ptr() as *const *const c_void) };
        if cur_sid.is_null() || logon_sid.is_null() {
            return false;
        }
        unsafe { EqualSid(cur_sid, logon_sid) != 0 }
    }

    fn try_logon_verify(user: &[u16], domain: &[u16], pass: &[u16]) -> Result<bool, u32> {
        let domain_ptr = if domain.first().copied().unwrap_or(0) == 0 {
            std::ptr::null()
        } else {
            domain.as_ptr()
        };
        let mut token: isize = 0;
        let ok = unsafe {
            LogonUserW(
                user.as_ptr(),
                domain_ptr,
                pass.as_ptr(),
                LOGON32_LOGON_INTERACTIVE,
                LOGON32_PROVIDER_DEFAULT,
                &mut token,
            )
        };
        if ok != 0 {
            let _token_guard = HandleGuard(token);
            return Ok(token_matches_current_user(token));
        }
        let err = unsafe { GetLastError() };
        if err == ERROR_LOGON_TYPE_NOT_GRANTED {
            let mut net_token: isize = 0;
            let net_ok = unsafe {
                LogonUserW(
                    user.as_ptr(),
                    domain_ptr,
                    pass.as_ptr(),
                    LOGON32_LOGON_NETWORK,
                    LOGON32_PROVIDER_DEFAULT,
                    &mut net_token,
                )
            };
            if net_ok != 0 {
                let _net_guard = HandleGuard(net_token);
                return Ok(token_matches_current_user(net_token));
            }
            return Err(unsafe { GetLastError() });
        }
        Err(err)
    }

    fn zeroize_string_local(s: &mut String) {
        // SAFETY: zeroing all bytes of a String leaves valid UTF-8 (NUL bytes).
        let bytes = unsafe { s.as_bytes_mut() };
        zeroize_bytes(bytes);
        s.clear();
    }

    fn utf16_nul_to_string(buf: &[u16]) -> String {
        let len = buf.iter().position(|&u| u == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }

    pub fn verify_windows_user_consent(
        owner_hwnd: isize,
        caption: &str,
        message: &str,
    ) -> Result<bool, String> {
        match try_winrt_user_consent(owner_hwnd, message) {
            WinRtConsentOutcome::Verified => return Ok(true),
            WinRtConsentOutcome::Denied => return Ok(false),
            WinRtConsentOutcome::Unavailable | WinRtConsentOutcome::FallbackToCredUi => {}
        }
        verify_via_credui_fallback(owner_hwnd, caption, message)
    }

    fn verify_via_credui_fallback(
        owner_hwnd: isize,
        caption: &str,
        message: &str,
    ) -> Result<bool, String> {
        let caption_w: Vec<u16> = caption.encode_utf16().chain(std::iter::once(0)).collect();
        let message_w: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
        let ui_info = CREDUI_INFOW {
            cb_size: std::mem::size_of::<CREDUI_INFOW>() as u32,
            hwnd_parent: owner_hwnd,
            psz_message_text: message_w.as_ptr(),
            psz_caption_text: caption_w.as_ptr(),
            hbm_banner: 0,
        };

        let mut auth_package: u32 = 0;
        let mut auth_error: u32 = 0;

        for _ in 0..MAX_AUTH_ATTEMPTS {
            let mut out_buf: *mut c_void = std::ptr::null_mut();
            let mut out_size: u32 = 0;
            let mut save_flag: i32 = 0;

            let code = unsafe {
                CredUIPromptForWindowsCredentialsW(
                    &ui_info,
                    auth_error,
                    &mut auth_package,
                    std::ptr::null(),
                    0,
                    &mut out_buf,
                    &mut out_size,
                    &mut save_flag,
                    CREDUIWIN_ENUMERATE_CURRENT_USER,
                )
            };

            let _buf_guard = AuthBufferGuard {
                ptr: out_buf,
                size: out_size,
            };

            match code {
                ERROR_SUCCESS => {
                    if out_buf.is_null() || out_size == 0 {
                        return Ok(false);
                    }
                    let mut user_buf = vec![0u16; 512];
                    let mut domain_buf = vec![0u16; 512];
                    let mut pass_buf = vec![0u16; 512];
                    let mut user_len = user_buf.len() as u32;
                    let mut domain_len = domain_buf.len() as u32;
                    let mut pass_len = pass_buf.len() as u32;

                    let mut unpacked = unsafe {
                        CredUnPackAuthenticationBufferW(
                            0,
                            out_buf,
                            out_size,
                            user_buf.as_mut_ptr(),
                            &mut user_len,
                            domain_buf.as_mut_ptr(),
                            &mut domain_len,
                            pass_buf.as_mut_ptr(),
                            &mut pass_len,
                        )
                    };

                    if unpacked == 0 && unsafe { GetLastError() } == ERROR_INSUFFICIENT_BUFFER {
                        let req_u = user_len.max(user_buf.len() as u32);
                        let req_d = domain_len.max(domain_buf.len() as u32);
                        let req_p = pass_len.max(pass_buf.len() as u32);
                        if req_u <= MAX_UNPACK_CHARS
                            && req_d <= MAX_UNPACK_CHARS
                            && req_p <= MAX_UNPACK_CHARS
                        {
                            zeroize_u16_buf(&mut user_buf);
                            zeroize_u16_buf(&mut domain_buf);
                            zeroize_u16_buf(&mut pass_buf);
                            user_buf.resize(req_u as usize, 0);
                            domain_buf.resize(req_d as usize, 0);
                            pass_buf.resize(req_p as usize, 0);
                            user_len = user_buf.len() as u32;
                            domain_len = domain_buf.len() as u32;
                            pass_len = pass_buf.len() as u32;
                            unpacked = unsafe {
                                CredUnPackAuthenticationBufferW(
                                    0,
                                    out_buf,
                                    out_size,
                                    user_buf.as_mut_ptr(),
                                    &mut user_len,
                                    domain_buf.as_mut_ptr(),
                                    &mut domain_len,
                                    pass_buf.as_mut_ptr(),
                                    &mut pass_len,
                                )
                            };
                        }
                    }

                    if unpacked == 0 || user_buf.first().copied().unwrap_or(0) == 0 {
                        zeroize_u16_buf(&mut user_buf);
                        zeroize_u16_buf(&mut domain_buf);
                        zeroize_u16_buf(&mut pass_buf);
                        return Ok(false);
                    }

                    let mut raw_user_str = utf16_nul_to_string(&user_buf);
                    let mut raw_domain_str = utf16_nul_to_string(&domain_buf);
                    let (mut eff_user_str, mut eff_domain_opt) =
                        split_domain_and_username(&raw_user_str, &raw_domain_str);
                    zeroize_string_local(&mut raw_user_str);
                    zeroize_string_local(&mut raw_domain_str);

                    let mut eff_user_w: Vec<u16> = eff_user_str
                        .encode_utf16()
                        .chain(std::iter::once(0))
                        .collect();
                    let mut eff_domain_w: Vec<u16> = eff_domain_opt
                        .as_deref()
                        .unwrap_or("")
                        .encode_utf16()
                        .chain(std::iter::once(0))
                        .collect();
                    zeroize_string_local(&mut eff_user_str);
                    if let Some(ref mut d) = eff_domain_opt {
                        zeroize_string_local(d);
                    }

                    let verify_res = try_logon_verify(&eff_user_w, &eff_domain_w, &pass_buf);

                    zeroize_u16_buf(&mut eff_user_w);
                    zeroize_u16_buf(&mut eff_domain_w);
                    zeroize_u16_buf(&mut user_buf);
                    zeroize_u16_buf(&mut domain_buf);
                    zeroize_u16_buf(&mut pass_buf);

                    match verify_res {
                        Ok(true) => return Ok(true),
                        Ok(false) | Err(ERROR_LOGON_FAILURE) => {
                            auth_error = ERROR_LOGON_FAILURE;
                        }
                        Err(_) => {
                            return Ok(false);
                        }
                    }
                }
                ERROR_CANCELLED => return Ok(false),
                other => {
                    return Err(format!(
                        "Windows kimlik doğrulaması başlatılamadı (kod {other})."
                    ));
                }
            }
        }

        Ok(false)
    }
}

/// Prompts the Windows user to verify their OS credentials (Windows Hello / local password)
/// before sensitive vault operations (reveal, copy, CSV export).
/// Returns `Ok(true)` when verified, `Ok(false)` when cancelled or failed verification,
/// or `Err(...)` if the OS prompt could not be displayed.
#[cfg(windows)]
pub fn verify_windows_user_consent(
    owner_hwnd: isize,
    caption: &str,
    message: &str,
) -> Result<bool, String> {
    os_auth::verify_windows_user_consent(owner_hwnd, caption, message)
}

#[cfg(not(windows))]
pub fn verify_windows_user_consent(
    _owner_hwnd: isize,
    _caption: &str,
    _message: &str,
) -> Result<bool, String> {
    Err("Windows kimlik doğrulaması bu platformda desteklenmiyor.".to_string())
}

pub fn encrypt_password(plaintext: &str) -> Result<Vec<u8>, String> {
    dpapi::encrypt(plaintext)
}

pub fn decrypt_password(blob: &[u8]) -> Result<String, String> {
    dpapi::decrypt(blob)
}

/// Builds a safe, injection-proof JavaScript snippet that fills login forms (including React/Vue
/// controlled inputs and username-only first-step flows like Google Sign-In) without submitting.
pub fn build_autofill_js(username: &str, password: &str) -> String {
    let user_json = serde_json::to_string(username)
        .unwrap_or_else(|_| "\"\"".to_string())
        .replace("</", "<\\/");
    let pass_json = serde_json::to_string(password)
        .unwrap_or_else(|_| "\"\"".to_string())
        .replace("</", "<\\/");

    format!(
        r#"(function(){{try{{var u={user_json};var p={pass_json};var setter=(Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype,'value')||{{}}).set;function vis(el){{if(!el||el.disabled||el.readOnly)return false;var st=window.getComputedStyle(el);if(!st||st.display==='none'||st.visibility==='hidden'||parseFloat(st.opacity)===0)return false;var r=el.getBoundingClientRect();return r.width>0&&r.height>0;}}var trSearchRe=/(?:^|[^a-z\u00e7\u011f\u0131\u00f6\u015f\u00fc])ara(?:ma)?(?:[^a-z\u00e7\u011f\u0131\u00f6\u015f\u00fc]|$)/i;function isSearch(el){{if(!el)return true;var t=(el.type||'').toLowerCase();if(t==='search')return true;if((el.getAttribute('role')||'').toLowerCase()==='combobox')return true;if((el.name||'').toLowerCase()==='q')return true;var ph=(el.placeholder||'').toLowerCase();var al=(el.getAttribute('aria-label')||'').toLowerCase();return ph.indexOf('search')!==-1||al.indexOf('search')!==-1||trSearchRe.test(ph)||trSearchRe.test(al);}}var step1TokRe=/(?:email|e-?mail|e-?posta|user(?:name)?|kullan[i\u0131]c[i\u0131]|login|account|hesap)/i;function isStep1User(el){{if(!el)return false;var t=(el.type||'text').toLowerCase();if(t!=='email'&&t!=='text'&&t!=='tel'&&t!=='')return false;if(t==='email')return true;var ac=(el.getAttribute('autocomplete')||'').toLowerCase();if(ac.indexOf('username')!==-1||ac.indexOf('email')!==-1)return true;return step1TokRe.test(el.name||'')||step1TokRe.test(el.id||'')||step1TokRe.test(el.placeholder||'');}}function collectInputs(root,depth){{var out=[];depth=depth||0;if(depth>6||!root||!root.querySelectorAll)return out;var nodes=root.querySelectorAll('*');for(var i=0;i<nodes.length;i++){{var el=nodes[i];if(el.tagName==='INPUT')out.push(el);if(el.shadowRoot){{var sub=collectInputs(el.shadowRoot,depth+1);for(var j=0;j<sub.length;j++)out.push(sub[j]);}}if(el.tagName==='IFRAME'){{try{{if(el.contentDocument){{var fsub=collectInputs(el.contentDocument,depth+1);for(var k=0;k<fsub.length;k++)out.push(fsub[k]);}}}}catch(_){{}}}}}}return out;}}function setVal(el,val){{if(!el)return;el.dispatchEvent(new KeyboardEvent('keydown',{{bubbles:true,composed:true}}));if(setter){{setter.call(el,val);}}else{{el.value=val;}}el.dispatchEvent(new Event('input',{{bubbles:true,composed:true}}));el.dispatchEvent(new KeyboardEvent('keyup',{{bubbles:true,composed:true}}));el.dispatchEvent(new Event('change',{{bubbles:true,composed:true}}));el.dispatchEvent(new Event('blur',{{bubbles:true,composed:true}}));}}var userSel='input[type="email"],input[type="text"],input[autocomplete*="user" i],input[autocomplete="email" i],input[name*="user" i],input[name*="email" i],input[name*="login" i]';var allInputs=collectInputs(document,0);var pwList=allInputs.filter(function(el){{return el.matches('input[type="password"]')&&vis(el);}});var activeForm=document.activeElement&&document.activeElement.form?document.activeElement.form:null;var pw=null;if(activeForm){{pw=pwList.find(function(el){{return el.form===activeForm;}})||null;}}if(!pw&&pwList.length>0){{pw=pwList[0];}}if(pw){{var scopeInputs=pw.form?collectInputs(pw.form,0):allInputs;var pwIdx=scopeInputs.indexOf(pw);if(pwIdx===-1){{scopeInputs=allInputs;pwIdx=scopeInputs.indexOf(pw);}}var userEl=null;for(var i=pwIdx-1;i>=0;i--){{var c=scopeInputs[i];if(c!==pw&&c.matches(userSel)&&vis(c)&&!isSearch(c)){{userEl=c;break;}}}}if(!userEl&&pw.form){{for(var j=pwIdx+1;j<scopeInputs.length;j++){{var c2=scopeInputs[j];if(c2!==pw&&c2.matches(userSel)&&vis(c2)&&!isSearch(c2)){{userEl=c2;break;}}}}}}if(userEl&&u.length>0){{setVal(userEl,u);}}if(p.length>0){{setVal(pw,p);pw.focus();}}return;}}if(u.length>0){{var step1=allInputs.filter(function(el){{return isStep1User(el)&&vis(el)&&!isSearch(el);}});if(step1.length>0){{setVal(step1[0],u);step1[0].focus();}}}}}}catch(_){{}}}})();"#
    )
}

/// Builds a lightweight `AddScriptToExecuteOnDocumentCreated` script that observes login
/// submissions on `https:` top-level documents and posts `{ type: 'anvil_pw_capture', ... }`
/// via `window.chrome.webview.postMessage(...)` so the host can prompt the user to save/update
/// credentials.
pub fn build_password_capture_doc_created_js(nonce: &str) -> String {
    let nonce_json = serde_json::to_string(nonce)
        .unwrap_or_else(|_| "\"\"".to_string())
        .replace("</", "<\\/");

    format!(
        r#"(function(){{try{{var wv=window.chrome&&window.chrome.webview;if(!wv||typeof wv.postMessage!=='function')return;var postMsg=wv.postMessage.bind(wv);if(window!==window.top||location.protocol!=='https:')return;if(window.__anvilPwCaptureInstalled)return;window.__anvilPwCaptureInstalled=true;var NONCE={nonce_json};var lastUser='';var lastSent='';var trSearchRe=/(?:^|[^a-z\u00e7\u011f\u0131\u00f6\u015f\u00fc])ara(?:ma)?(?:[^a-z\u00e7\u011f\u0131\u00f6\u015f\u00fc]|$)/i;var userSel='input[type="email"],input[type="text"],input[type="tel"],input[autocomplete*="user" i],input[autocomplete="email" i],input[name*="user" i],input[name*="email" i],input[name*="login" i]';function vis(el){{if(!el||el.disabled||(el.type||'').toLowerCase()==='hidden')return false;var st=window.getComputedStyle(el);if(!st||st.display==='none'||st.visibility==='hidden'||parseFloat(st.opacity)===0)return false;var r=el.getBoundingClientRect();return r.width>0&&r.height>0;}}function isSearch(el){{if(!el)return true;var t=(el.type||'').toLowerCase();if(t==='search')return true;if((el.getAttribute('role')||'').toLowerCase()==='combobox')return true;if((el.name||'').toLowerCase()==='q')return true;var ph=(el.placeholder||'').toLowerCase();var al=(el.getAttribute('aria-label')||'').toLowerCase();return ph.indexOf('search')!==-1||al.indexOf('search')!==-1||trSearchRe.test(ph)||trSearchRe.test(al);}}function collectInputs(root,depth){{var out=[];depth=depth||0;if(depth>6||!root||!root.querySelectorAll)return out;var nodes=root.querySelectorAll('*');for(var i=0;i<nodes.length;i++){{var el=nodes[i];if(el.tagName==='INPUT')out.push(el);if(el.shadowRoot){{var sub=collectInputs(el.shadowRoot,depth+1);for(var j=0;j<sub.length;j++)out.push(sub[j]);}}}}return out;}}function isUserCand(el){{return !!(el&&el.matches&&el.matches(userSel)&&vis(el)&&!isSearch(el));}}function extractFrom(scope,preferredPw){{var allDoc=collectInputs(document,0);var scopeInputs=scope&&scope!==document?collectInputs(scope,0):allDoc;var pw=null;if(preferredPw&&(preferredPw.type||'').toLowerCase()==='password'&&vis(preferredPw)&&preferredPw.value&&preferredPw.value.length<=256){{pw=preferredPw;}}if(!pw){{for(var i=0;i<scopeInputs.length;i++){{var el=scopeInputs[i];if((el.type||'').toLowerCase()==='password'&&vis(el)&&el.value&&el.value.length<=256){{pw=el;break;}}}}}}if(!pw)return null;var pwIdx=scopeInputs.indexOf(pw);if(pwIdx===-1){{scopeInputs=allDoc;pwIdx=scopeInputs.indexOf(pw);}}var u='';for(var j=pwIdx-1;j>=0;j--){{var c=scopeInputs[j];if(c!==pw&&isUserCand(c)){{var v=(c.value||'').trim();if(v.length>0&&v.length<=256){{u=v;break;}}}}}}if(!u&&lastUser){{u=lastUser;}}return {{u:u,p:pw.value}};}}function emit(u,p){{if(typeof p!=='string'||p.length===0||p.length>256)return;var cleanU=(typeof u==='string'?u.trim():'').slice(0,256);var key=location.origin+'\u0000'+cleanU+'\u0000'+p;if(key===lastSent)return;lastSent=key;postMsg({{type:'anvil_pw_capture',nonce:NONCE,origin:location.origin,url:location.href,username:cleanU,password:p}});}}document.addEventListener('change',function(ev){{if(!ev||!ev.isTrusted)return;var path=ev.composedPath?ev.composedPath():[ev.target];var t=path[0];if(!t||t.tagName!=='INPUT')return;var ty=(t.type||'').toLowerCase();if(ty==='password'){{if(t.value&&t.value.length<=256){{var pair=extractFrom(t.form||document,t);if(pair&&pair.u)lastUser=pair.u;}}}}else if(isUserCand(t)){{var v=(t.value||'').trim();if(v.length>0&&v.length<=256)lastUser=v;}}}},true);document.addEventListener('submit',function(ev){{if(!ev||!ev.isTrusted)return;var form=ev.target&&ev.target.tagName==='FORM'?ev.target:document;var pair=extractFrom(form,null);if(pair)emit(pair.u,pair.p);}},true);document.addEventListener('click',function(ev){{if(!ev||!ev.isTrusted)return;var path=ev.composedPath?ev.composedPath():[ev.target];var btn=null;for(var i=0;i<path.length;i++){{var n=path[i];if(!n||!n.tagName)continue;var tag=n.tagName;var nType=(n.type||'').toLowerCase();if(tag==='BUTTON'||(tag==='INPUT'&&(nType==='submit'||nType==='button'))||(n.getAttribute&&n.getAttribute('role')==='button')){{btn=n;break;}}}}if(!btn)return;var pair=extractFrom(btn.form||document,null);if(pair)emit(pair.u,pair.p);}},true);document.addEventListener('keydown',function(ev){{if(!ev||!ev.isTrusted||ev.key!=='Enter')return;var path=ev.composedPath?ev.composedPath():[ev.target];var t=path[0];if(!t||t.tagName!=='INPUT')return;var pair=extractFrom(t.form||document,(t.type||'').toLowerCase()==='password'?t:null);if(pair)emit(pair.u,pair.p);}},true);}}catch(_){{}}}})();"#
    )
}

#[cfg(windows)]
mod win_dialogs {
    use std::ffi::c_void;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
    const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
    const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;
    const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
    const OFN_EXPLORER: u32 = 0x0008_0000;

    const BIF_RETURNONLYFSDIRS: u32 = 0x0000_0001;
    const BIF_NEWDIALOGSTYLE: u32 = 0x0000_0040;
    const BIF_USENEWUI: u32 = 0x0000_0050;

    #[repr(C)]
    #[allow(clippy::upper_case_acronyms)]
    struct OPENFILENAMEW {
        l_struct_size: u32,
        hwnd_owner: isize,
        h_instance: isize,
        lpstr_filter: *const u16,
        lpstr_custom_filter: *mut u16,
        n_max_custom_filter: u32,
        n_filter_index: u32,
        lpstr_file: *mut u16,
        n_max_file: u32,
        lpstr_file_title: *mut u16,
        n_max_file_title: u32,
        lpstr_initial_dir: *const u16,
        lpstr_title: *const u16,
        flags: u32,
        n_file_offset: u16,
        n_file_extension: u16,
        lpstr_def_ext: *const u16,
        l_cust_data: isize,
        lpfn_hook: usize,
        lp_template_name: *const u16,
        pv_reserved: *mut c_void,
        dw_reserved: u32,
        flags_ex: u32,
    }

    #[repr(C)]
    #[allow(clippy::upper_case_acronyms)]
    struct BROWSEINFOW {
        hwnd_owner: isize,
        pidl_root: *const c_void,
        psz_display_name: *mut u16,
        lpsz_title: *const u16,
        ul_flags: u32,
        lpfn: usize,
        l_param: isize,
        i_image: i32,
    }

    #[link(name = "comdlg32")]
    extern "system" {
        fn GetOpenFileNameW(lpofn: *mut OPENFILENAMEW) -> i32;
        fn GetSaveFileNameW(lpofn: *mut OPENFILENAMEW) -> i32;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHBrowseForFolderW(lpbi: *mut BROWSEINFOW) -> *mut c_void;
        fn SHGetPathFromIDListW(pidl: *const c_void, psz_path: *mut u16) -> i32;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(pv: *mut c_void);
    }

    struct CoTaskGuard(*mut c_void);

    impl Drop for CoTaskGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CoTaskMemFree(self.0);
                }
                self.0 = std::ptr::null_mut();
            }
        }
    }

    pub fn pick_csv(owner_hwnd: isize) -> Option<PathBuf> {
        let filter: Vec<u16> = "CSV Dosyaları (*.csv)\0*.csv\0Tüm Dosyalar (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let mut file_buf = vec![0u16; 4096];
        let mut ofn = OPENFILENAMEW {
            l_struct_size: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwnd_owner: owner_hwnd,
            h_instance: 0,
            lpstr_filter: filter.as_ptr(),
            lpstr_custom_filter: std::ptr::null_mut(),
            n_max_custom_filter: 0,
            n_filter_index: 1,
            lpstr_file: file_buf.as_mut_ptr(),
            n_max_file: file_buf.len() as u32,
            lpstr_file_title: std::ptr::null_mut(),
            n_max_file_title: 0,
            lpstr_initial_dir: std::ptr::null(),
            lpstr_title: std::ptr::null(),
            flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
            n_file_offset: 0,
            n_file_extension: 0,
            lpstr_def_ext: std::ptr::null(),
            l_cust_data: 0,
            lpfn_hook: 0,
            lp_template_name: std::ptr::null(),
            pv_reserved: std::ptr::null_mut(),
            dw_reserved: 0,
            flags_ex: 0,
        };
        let ok = unsafe { GetOpenFileNameW(&mut ofn) };
        if ok == 0 {
            return None;
        }
        let len = file_buf
            .iter()
            .position(|&u| u == 0)
            .unwrap_or(file_buf.len());
        if len == 0 {
            return None;
        }
        Some(PathBuf::from(OsString::from_wide(&file_buf[..len])))
    }

    pub fn pick_bookmarks(owner_hwnd: isize) -> Option<PathBuf> {
        let filter: Vec<u16> =
            "Yer İmleri (*.html;*.htm;*.json;Bookmarks;Bookmarks.bak;Account Bookmarks;Account Bookmarks.bak)\0*.html;*.htm;*.json;Bookmarks;Bookmarks.bak;Account Bookmarks;Account Bookmarks.bak\0HTML Dosyaları (*.html;*.htm)\0*.html;*.htm\0Tüm Dosyalar (*.*)\0*.*\0\0"
                .encode_utf16()
                .collect();
        let mut file_buf = vec![0u16; 4096];
        let mut ofn = OPENFILENAMEW {
            l_struct_size: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwnd_owner: owner_hwnd,
            h_instance: 0,
            lpstr_filter: filter.as_ptr(),
            lpstr_custom_filter: std::ptr::null_mut(),
            n_max_custom_filter: 0,
            n_filter_index: 1,
            lpstr_file: file_buf.as_mut_ptr(),
            n_max_file: file_buf.len() as u32,
            lpstr_file_title: std::ptr::null_mut(),
            n_max_file_title: 0,
            lpstr_initial_dir: std::ptr::null(),
            lpstr_title: std::ptr::null(),
            flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
            n_file_offset: 0,
            n_file_extension: 0,
            lpstr_def_ext: std::ptr::null(),
            l_cust_data: 0,
            lpfn_hook: 0,
            lp_template_name: std::ptr::null(),
            pv_reserved: std::ptr::null_mut(),
            dw_reserved: 0,
            flags_ex: 0,
        };
        let ok = unsafe { GetOpenFileNameW(&mut ofn) };
        if ok == 0 {
            return None;
        }
        let len = file_buf
            .iter()
            .position(|&u| u == 0)
            .unwrap_or(file_buf.len());
        if len == 0 {
            return None;
        }
        Some(PathBuf::from(OsString::from_wide(&file_buf[..len])))
    }

    pub fn save_file(
        owner_hwnd: isize,
        filter: &str,
        default_ext: &str,
        default_name: &str,
    ) -> Option<PathBuf> {
        let filter_w = super::encode_win32_filter(filter);
        let mut ext_w: Vec<u16> = default_ext.trim_start_matches('.').encode_utf16().collect();
        ext_w.push(0);
        let mut file_buf = vec![0u16; 4096];
        let name_w: Vec<u16> = default_name.encode_utf16().collect();
        let copy_len = name_w.len().min(file_buf.len().saturating_sub(1));
        file_buf[..copy_len].copy_from_slice(&name_w[..copy_len]);
        let mut ofn = OPENFILENAMEW {
            l_struct_size: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwnd_owner: owner_hwnd,
            h_instance: 0,
            lpstr_filter: filter_w.as_ptr(),
            lpstr_custom_filter: std::ptr::null_mut(),
            n_max_custom_filter: 0,
            n_filter_index: 1,
            lpstr_file: file_buf.as_mut_ptr(),
            n_max_file: file_buf.len() as u32,
            lpstr_file_title: std::ptr::null_mut(),
            n_max_file_title: 0,
            lpstr_initial_dir: std::ptr::null(),
            lpstr_title: std::ptr::null(),
            flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
            n_file_offset: 0,
            n_file_extension: 0,
            lpstr_def_ext: if default_ext.trim().is_empty() {
                std::ptr::null()
            } else {
                ext_w.as_ptr()
            },
            l_cust_data: 0,
            lpfn_hook: 0,
            lp_template_name: std::ptr::null(),
            pv_reserved: std::ptr::null_mut(),
            dw_reserved: 0,
            flags_ex: 0,
        };
        let ok = unsafe { GetSaveFileNameW(&mut ofn) };
        if ok == 0 {
            return None;
        }
        let len = file_buf
            .iter()
            .position(|&u| u == 0)
            .unwrap_or(file_buf.len());
        if len == 0 {
            return None;
        }
        Some(PathBuf::from(OsString::from_wide(&file_buf[..len])))
    }

    pub fn pick_folder(owner_hwnd: isize, title: &str) -> Option<PathBuf> {
        let mut display_buf = vec![0u16; 260];
        let mut title_w: Vec<u16> = title.encode_utf16().collect();
        title_w.push(0);
        let mut bi = BROWSEINFOW {
            hwnd_owner: owner_hwnd,
            pidl_root: std::ptr::null(),
            psz_display_name: display_buf.as_mut_ptr(),
            lpsz_title: title_w.as_ptr(),
            ul_flags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_USENEWUI,
            lpfn: 0,
            l_param: 0,
            i_image: 0,
        };
        let pidl = unsafe { SHBrowseForFolderW(&mut bi) };
        if pidl.is_null() {
            return None;
        }
        let guard = CoTaskGuard(pidl);
        let mut path_buf = vec![0u16; 1024];
        let ok = unsafe { SHGetPathFromIDListW(guard.0, path_buf.as_mut_ptr()) };
        if ok == 0 {
            return None;
        }
        let len = path_buf
            .iter()
            .position(|&u| u == 0)
            .unwrap_or(path_buf.len());
        if len == 0 {
            return None;
        }
        Some(PathBuf::from(OsString::from_wide(&path_buf[..len])))
    }
}

#[cfg(any(windows, test))]
pub(crate) fn encode_win32_filter(filter: &str) -> Vec<u16> {
    let mut wide: Vec<u16> = if filter.contains('\0') {
        filter.encode_utf16().collect()
    } else {
        let mut s = String::with_capacity(filter.len() + 2);
        for ch in filter.chars() {
            if ch == '|' {
                s.push('\0');
            } else {
                s.push(ch);
            }
        }
        s.encode_utf16().collect()
    };
    while wide.len() < 2 || wide[wide.len() - 1] != 0 || wide[wide.len() - 2] != 0 {
        wide.push(0);
    }
    wide
}

#[cfg(windows)]
pub fn pick_csv_file_dialog(owner_hwnd: isize) -> Option<PathBuf> {
    win_dialogs::pick_csv(owner_hwnd)
}

#[cfg(windows)]
pub fn pick_bookmarks_file_dialog(owner_hwnd: isize) -> Option<PathBuf> {
    win_dialogs::pick_bookmarks(owner_hwnd)
}

#[cfg(windows)]
pub fn save_file_dialog(
    owner_hwnd: isize,
    filter: &str,
    default_ext: &str,
    default_name: &str,
) -> Option<PathBuf> {
    win_dialogs::save_file(owner_hwnd, filter, default_ext, default_name)
}

#[cfg(windows)]
pub fn pick_folder_dialog(owner_hwnd: isize, title: &str) -> Option<PathBuf> {
    win_dialogs::pick_folder(owner_hwnd, title)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_credential_host_handles_schemes_www_ports_and_rejects_invalid() {
        assert_eq!(
            normalize_credential_host("https://WWW.Example.COM./login?a=1"),
            Some("example.com".to_string())
        );
        assert_eq!(
            normalize_credential_host("https://example.com:443/login"),
            Some("example.com".to_string())
        );
        assert_eq!(
            normalize_credential_host("http://example.com:80/login"),
            Some("example.com".to_string())
        );
        assert_eq!(
            normalize_credential_host("http://accounts.google.com:8443/signin"),
            Some("accounts.google.com:8443".to_string())
        );
        assert_eq!(
            normalize_credential_host("https://intranet.corp:8443/login"),
            Some("intranet.corp:8443".to_string())
        );
        assert_ne!(
            normalize_credential_host("https://intranet.corp:8443/login"),
            normalize_credential_host("https://intranet.corp/login")
        );
        assert_eq!(
            normalize_credential_host("www.www.example.com/path"),
            Some("www.example.com".to_string())
        );
        assert_eq!(
            normalize_credential_host("example.com/login"),
            Some("example.com".to_string())
        );
        assert_eq!(
            normalize_credential_host("localhost:3000/app"),
            Some("localhost:3000".to_string())
        );
        assert_eq!(
            normalize_credential_host("http://localhost:8080/app"),
            Some("localhost:8080".to_string())
        );
        assert_eq!(
            normalize_credential_host("http://localhost:80/app"),
            Some("localhost:80".to_string())
        );
        assert_eq!(
            normalize_credential_host("http://localhost/app"),
            Some("localhost:80".to_string())
        );
        assert_eq!(
            normalize_credential_host("https://localhost/app"),
            Some("localhost:443".to_string())
        );
        assert_ne!(
            normalize_credential_host("http://localhost/"),
            normalize_credential_host("https://localhost/")
        );
        assert_eq!(
            normalize_credential_host("example.com/redirect?next=https://evil.com"),
            Some("example.com".to_string())
        );
        assert_eq!(
            normalize_credential_host("http://127.0.0.1:5173/login"),
            Some("127.0.0.1:5173".to_string())
        );
        assert_eq!(
            normalize_credential_host("http://[::1]:8080/login"),
            Some("[::1]:8080".to_string())
        );
        assert_eq!(
            normalize_credential_host("https://www.localhost/"),
            Some("www.localhost".to_string())
        );

        for bad in [
            "",
            "   ",
            "javascript:alert(1)",
            "data:text/html,hi",
            "file:///C:/Windows/win.ini",
            "android://abc@com.example.app/",
            "chrome://settings",
            "anvil://home",
            "about:blank",
        ] {
            assert_eq!(normalize_credential_host(bad), None, "bad={bad:?}");
        }
    }

    #[test]
    fn parse_chrome_csv_handles_bom_quotes_newlines_aliases_and_limits() {
        let csv = concat!(
            "\u{feff}name,url,username,password,note\r\n",
            "\"Acme, \"\"Inc.\"\"\",https://www.acme.example/login,ali@acme.example,\"p@ss,word\nline2\",\"ilk satır\r\nikinci\"\r\n",
            ",github.com/login,dev,\" s3cr3t \",keep spaces\n",
            "EmptyPass,https://skip.example/,u,,no password\n",
            "EmptyUrl,,u,secret,no url\n",
            "BadScheme,javascript:alert(1),u,secret,skip\n",
            "\r\n"
        );
        let parsed = parse_google_chrome_csv(csv).expect("CSV should parse");
        assert_eq!(parsed.len(), 2);

        assert_eq!(parsed[0].site_name, "Acme, \"Inc.\"");
        assert_eq!(parsed[0].url, "https://www.acme.example/login");
        assert_eq!(parsed[0].host, "acme.example");
        assert_eq!(parsed[0].username, "ali@acme.example");
        assert_eq!(parsed[0].password, "p@ss,word\nline2");
        assert_eq!(parsed[0].note, "ilk satır\r\nikinci");

        assert_eq!(parsed[1].site_name, "github.com");
        assert_eq!(parsed[1].url, "https://github.com/login");
        assert_eq!(parsed[1].host, "github.com");
        assert_eq!(parsed[1].username, "dev");
        assert_eq!(parsed[1].password, " s3cr3t ");
        assert_eq!(parsed[1].note, "keep spaces");

        // Tolerate Turkish / alternate aliases.
        let alias_csv = "başlık,origin,kullanıcı adı,şifre,notlar\nÖrnek,https://ornek.tr/,veli,parola123,test";
        let alias_parsed = parse_google_chrome_csv(alias_csv).unwrap();
        assert_eq!(alias_parsed.len(), 1);
        assert_eq!(alias_parsed[0].site_name, "Örnek");
        assert_eq!(alias_parsed[0].host, "ornek.tr");
        assert_eq!(alias_parsed[0].username, "veli");
        assert_eq!(alias_parsed[0].password, "parola123");
        assert_eq!(alias_parsed[0].note, "test");

        let upper_tr = "BAŞLIK,URL,KULLANICI ADI,ŞİFRE,NOTLAR\nİyzico,https://www.iyzico.com/,ayse,gizli123,tr header";
        let upper_parsed = parse_google_chrome_csv(upper_tr).unwrap();
        assert_eq!(upper_parsed.len(), 1);
        assert_eq!(upper_parsed[0].site_name, "İyzico");
        assert_eq!(upper_parsed[0].host, "iyzico.com");
        assert_eq!(upper_parsed[0].username, "ayse");
        assert_eq!(upper_parsed[0].password, "gizli123");
        assert_eq!(upper_parsed[0].note, "tr header");

        // Exact Chrome column wins over alias when both exist.
        let mixed = "origin,url,pass,password\nhttps://wrong.example,https://right.example,wrong,right\n";
        let mixed_parsed = parse_google_chrome_csv(mixed).unwrap();
        assert_eq!(mixed_parsed[0].host, "right.example");
        assert_eq!(mixed_parsed[0].password, "right");

        // Missing required columns returns clear Turkish error.
        let err_missing = parse_google_chrome_csv("name,username\nSite,User\n").unwrap_err();
        assert!(err_missing.contains("url") && err_missing.contains("password"));
        let err_empty = parse_google_chrome_csv("\u{feff}\r\n   \n").unwrap_err();
        assert!(err_empty.contains("CSV"));

        // Safety cap at 20,000 rows.
        let mut big = String::from("url,username,password\n");
        for i in 0..20_050 {
            big.push_str(&format!("https://s{i}.example/,u{i},p{i}\n"));
        }
        let capped = parse_google_chrome_csv(&big).unwrap();
        assert_eq!(capped.len(), MAX_IMPORT_ROWS);
    }

    #[test]
    fn dpapi_encrypt_decrypt_roundtrip_and_tamper_rejection() {
        for sample in [
            "s3cr3t!",
            "şekerleme-İSTANBUL-🔐-123",
            "leading trailing ",
            "",
        ] {
            let blob = encrypt_password(sample).expect("encrypt should succeed");
            #[cfg(windows)]
            {
                assert!(!blob.is_empty());
                if !sample.is_empty() {
                    assert!(!blob.windows(sample.len()).any(|w| w == sample.as_bytes()));
                }
            }
            let back = decrypt_password(&blob).expect("decrypt should succeed");
            assert_eq!(back, sample);
        }

        assert!(decrypt_password(&[]).is_err());
        #[cfg(windows)]
        {
            let mut tampered = encrypt_password("secret-value").unwrap();
            let last = tampered.len() - 1;
            tampered[last] ^= 0xFF;
            assert!(decrypt_password(&tampered).is_err());
        }
    }

    #[test]
    fn build_autofill_js_escapes_injection_payloads_and_never_submits() {
        let user = "user\"'\\</script>\n\rş";
        let pass = "p@ss\"'\\</script>`${alert(1)}`";
        let js = build_autofill_js(user, pass);
        assert!(!js.contains("</script>"));
        assert!(js.contains("<\\/script>"));
        assert!(js.contains("HTMLInputElement.prototype"));
        assert!(js.contains("dispatchEvent(new Event('input'"));
        assert!(js.contains("dispatchEvent(new Event('change'"));
        assert!(js.contains("dispatchEvent(new Event('blur'"));
        assert!(!js.contains(".submit("));
        assert!(js.contains("try{"));
        assert!(js.contains("catch(_){}"));
        assert!(js.contains("shadowRoot"));
        assert!(js.contains("contentDocument"));
        assert!(js.contains("IFRAME"));
        assert!(js.contains("KeyboardEvent('keydown'"));
        assert!(js.contains("KeyboardEvent('keyup'"));
        assert!(js.contains("collectInputs"));
        assert!(js.contains("isSearch"));
        assert!(js.contains("t==='search'"));
        assert!(js.contains("combobox"));
        assert!(js.contains("aria-label"));
        assert!(js.contains("trSearchRe.test(ph)"));
        assert!(!js.contains("ph.indexOf('ara')"));
        assert!(js.contains("composed:true"));
        assert!(js.contains("input[type=\"password\"]"));
        assert!(js.contains("input[type=\"email\"]"));
        assert!(js.contains("isStep1User(el)"));
        assert!(
            !js.contains(",input[type=\"text\"]')&&vis(el)"),
            "bare input[type=text] must not be matched in passwordless step-1"
        );
        assert!(
            !js.contains("compareDocumentPosition"),
            "autofill must use tree-ordered collectInputs index instead of compareDocumentPosition for ShadowDOM"
        );
        assert!(
            !js.contains("DOCUMENT_POSITION_FOLLOWING"),
            "autofill must not depend on DOCUMENT_POSITION_FOLLOWING"
        );
        assert!(js.contains("scopeInputs.indexOf(pw)"));
    }

    #[test]
    fn build_password_capture_doc_created_js_guards_https_top_and_escapes_nonce() {
        let js = build_password_capture_doc_created_js("nonce-\"'</script>123");
        assert!(!js.contains("</script>"));
        assert!(js.contains("<\\/script>"));
        assert!(js.contains("var postMsg=wv.postMessage.bind(wv);"));
        assert!(js.contains("postMsg({type:'anvil_pw_capture'"));
        assert!(!js.contains("window.chrome.webview.postMessage("));
        assert!(js.contains("window!==window.top"));
        assert!(js.contains("location.protocol!=='https:'"));
        assert!(js.contains("origin:location.origin"));
        assert!(js.contains("url:location.href"));
        assert!(js.contains("addEventListener('submit',function(ev){if(!ev||!ev.isTrusted)return;"));
        assert!(js.contains("ev.isTrusted"));
        assert!(js.contains("<=256"));
        assert!(js.contains("addEventListener('change'"));
        assert!(js.contains("addEventListener('click'"));
        assert!(js.contains("shadowRoot"));
    }

    #[test]
    fn export_credentials_csv_roundtrips_with_quotes_and_newlines() {
        let rows = vec![
            (
                "Acme, \"Inc.\"".to_string(),
                "https://acme.example/login".to_string(),
                "ali@acme.example".to_string(),
                "p@ss,word\nline2".to_string(),
                "note".to_string(),
            ),
            (
                "Local".to_string(),
                "http://localhost:3000/".to_string(),
                "dev".to_string(),
                "s3cr3t".to_string(),
                String::new(),
            ),
        ];
        let csv = export_credentials_csv(&rows);
        assert!(csv.starts_with("name,url,username,password,note\r\n"));
        let reparsed = parse_google_chrome_csv(&csv).expect("exported CSV should reparse");
        assert_eq!(reparsed.len(), 2);
        assert_eq!(reparsed[0].site_name, rows[0].0);
        assert_eq!(reparsed[0].password, rows[0].3);
        assert_eq!(reparsed[1].host, "localhost:3000");
    }

    #[test]
    fn encode_win32_filter_converts_pipes_and_double_null_terminates() {
        let f = encode_win32_filter("HTML (*.html)|*.html|All (*.*)|*.*");
        assert!(f.ends_with(&[0, 0]));
        let nul_count = f.iter().filter(|&&u| u == 0).count();
        assert_eq!(nul_count, 5);
        let pre = encode_win32_filter("CSV (*.csv)\0*.csv\0\0");
        assert!(pre.ends_with(&[0, 0]));
    }

    #[test]
    fn split_domain_and_username_handles_backslash_and_upn() {
        assert_eq!(
            split_domain_and_username("DESKTOP-FQ9IQ18\\Bilgi_Islem_2", ""),
            (
                "Bilgi_Islem_2".to_string(),
                Some("DESKTOP-FQ9IQ18".to_string())
            )
        );
        assert_eq!(
            split_domain_and_username("Bilgi_Islem_2", "DESKTOP-FQ9IQ18"),
            (
                "Bilgi_Islem_2".to_string(),
                Some("DESKTOP-FQ9IQ18".to_string())
            )
        );
        // UPN must keep domain = None so LogonUserW handles it properly.
        assert_eq!(
            split_domain_and_username("user@example.com", ""),
            ("user@example.com".to_string(), None)
        );
        assert_eq!(
            split_domain_and_username("LocalUser", ""),
            ("LocalUser".to_string(), None)
        );
        assert_eq!(
            split_domain_and_username("\\OnlyUser", ""),
            ("OnlyUser".to_string(), None)
        );
    }

    #[cfg(windows)]
    #[test]
    fn winrt_verification_result_maps_device_busy_to_credui_fallback() {
        use super::os_auth::{map_winrt_verification_result, WinRtConsentOutcome};

        assert_eq!(
            map_winrt_verification_result(Ok(0)),
            WinRtConsentOutcome::Verified
        );
        assert_eq!(
            map_winrt_verification_result(Ok(1)),
            WinRtConsentOutcome::Unavailable
        );
        assert_eq!(
            map_winrt_verification_result(Ok(2)),
            WinRtConsentOutcome::Unavailable
        );
        assert_eq!(
            map_winrt_verification_result(Ok(3)),
            WinRtConsentOutcome::Unavailable
        );
        // DeviceBusy (4) must fall back cleanly to CredUI password auth instead of Denied.
        assert_eq!(
            map_winrt_verification_result(Ok(4)),
            WinRtConsentOutcome::FallbackToCredUi
        );
        assert_eq!(
            map_winrt_verification_result(Ok(5)),
            WinRtConsentOutcome::Denied
        );
        assert_eq!(
            map_winrt_verification_result(Ok(6)),
            WinRtConsentOutcome::Denied
        );
        assert_eq!(
            map_winrt_verification_result(Err(-1)),
            WinRtConsentOutcome::Denied
        );
    }
}
