use std::net::Ipv4Addr;

use url::Url;

use crate::config::{canonical_internal_url, SearchEngine};

const COMMON_FILE_EXTENSIONS: &[&str] = &[
    "rs", "md", "json", "toml", "yaml", "yml", "html", "htm", "css", "scss", "js", "ts", "tsx",
    "jsx", "mjs", "cjs", "py", "go", "java", "kt", "c", "cpp", "h", "hpp", "cs", "swift", "rb",
    "php", "sh", "ps1", "bat", "cmd", "sql", "xml", "csv", "tsv", "txt", "log", "ini", "cfg",
    "conf", "env", "lock", "png", "jpg", "jpeg", "gif", "webp", "svg", "ico", "bmp", "pdf", "doc",
    "docx", "xls", "xlsx", "ppt", "pptx", "zip", "rar", "7z", "tar", "gz", "exe", "dll", "msi",
    "dmg", "apk", "iso", "mp3", "mp4", "wav", "avi", "mkv", "mov", "flac", "ogg", "wasm", "map",
    "bak", "tmp",
];

pub fn is_internal_url(url: &str) -> bool {
    canonical_internal_url(url).is_some()
}

pub fn resolve_omnibox(raw: &str, engine: SearchEngine) -> String {
    resolve_omnibox_with_custom(raw, engine, None)
}

pub fn resolve_omnibox_with_custom(
    raw: &str,
    engine: SearchEngine,
    custom_search_url: Option<&str>,
) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("about:blank") {
        return "about:blank".to_string();
    }
    if let Some(internal) = canonical_internal_url(trimmed) {
        return internal.to_string();
    }

    if let Some(bang_url) = resolve_search_bang(trimmed) {
        return bang_url;
    }

    if let Some(view_source) = resolve_view_source(trimmed) {
        return view_source;
    }

    if trimmed.chars().any(char::is_whitespace) {
        return search_with_custom(trimmed, engine, custom_search_url);
    }

    if let Some(pos) = trimmed
        .find("://")
        .filter(|&p| !trimmed[..p].contains(['/', '?', '#']))
    {
        let scheme = &trimmed[..pos];
        if scheme.eq_ignore_ascii_case("http")
            || scheme.eq_ignore_ascii_case("https")
            || scheme.eq_ignore_ascii_case("file")
        {
            if let Ok(parsed) = Url::parse(trimmed) {
                if scheme.eq_ignore_ascii_case("file") {
                    if is_safe_local_file_parsed(&parsed) {
                        return parsed.into();
                    }
                } else if parsed.host_str().is_some() {
                    return parsed.into();
                }
            }
        }
        return search_with_custom(trimmed, engine, custom_search_url);
    }

    let auth_end = trimmed.find(['/', '?', '#']).unwrap_or(trimmed.len());
    let authority = &trimmed[..auth_end];
    let rest = &trimmed[auth_end..];

    // Guard against scheme-less `user:pass@host` or bare credential-like `token@host`
    // leaking secrets to a search engine.
    if let Some((userinfo, host_part)) = authority.rsplit_once('@') {
        if !userinfo.is_empty()
            && !host_part.is_empty()
            && should_guard_bare_userinfo(userinfo, host_part, rest)
        {
            let stripped = format!("{host_part}{rest}");
            if let Some(scheme_prefixed) = resolve_authority_to_url(host_part, &stripped) {
                if let Ok(parsed) = Url::parse(&scheme_prefixed) {
                    if parsed.host_str().is_some() {
                        return parsed.into();
                    }
                }
            }
            if is_single_label_hostname(host_part) {
                if let Ok(parsed) = Url::parse(&format!("https://{stripped}")) {
                    if parsed.host_str().is_some() {
                        return parsed.into();
                    }
                }
            }
            return "about:blank".to_string();
        }
    }

    // Treat bare filenames like `README.md` or `main.rs` as search queries, not bogus domains.
    if rest.is_empty() && !authority.contains(':') && looks_like_filename(authority) {
        return search_with_custom(trimmed, engine, custom_search_url);
    }

    if let Some(scheme_prefixed) = resolve_authority_to_url(authority, trimmed) {
        if let Ok(parsed) = Url::parse(&scheme_prefixed) {
            if parsed.host_str().is_some() {
                return parsed.into();
            }
        }
    }

    search_with_custom(trimmed, engine, custom_search_url)
}

fn search_with_custom(
    query: &str,
    engine: SearchEngine,
    custom_search_url: Option<&str>,
) -> String {
    if let Some(template) = custom_search_url.map(str::trim).filter(|s| !s.is_empty()) {
        if template.contains("{query}") {
            let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
            let candidate = template.replace("{query}", &encoded);
            if let Ok(parsed) = Url::parse(&candidate) {
                if matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some() {
                    return parsed.into();
                }
            }
        }
    }
    engine.search_url(query)
}

fn resolve_search_bang(trimmed: &str) -> Option<String> {
    if !trimmed.starts_with('!') {
        return None;
    }
    let (bang, rest) = trimmed.split_once(char::is_whitespace)?;
    let query = rest.trim();
    if query.is_empty() {
        return None;
    }
    let encoded_url = match bang.to_ascii_lowercase().as_str() {
        "!g" => url::Url::parse_with_params("https://www.google.com/search", [("q", query)]),
        "!d" | "!ddg" => url::Url::parse_with_params("https://duckduckgo.com/", [("q", query)]),
        "!y" => url::Url::parse_with_params("https://yandex.com/search/", [("text", query)]),
        "!b" => url::Url::parse_with_params("https://www.bing.com/search", [("q", query)]),
        "!br" => url::Url::parse_with_params("https://search.brave.com/search", [("q", query)]),
        "!yt" => {
            url::Url::parse_with_params("https://www.youtube.com/results", [("search_query", query)])
        }
        "!gh" => url::Url::parse_with_params(
            "https://github.com/search",
            [("q", query), ("type", "repositories")],
        ),
        "!w" => {
            url::Url::parse_with_params("https://tr.wikipedia.org/w/index.php", [("search", query)])
        }
        _ => return None,
    };
    encoded_url.ok().map(String::from)
}

fn resolve_view_source(trimmed: &str) -> Option<String> {
    const PREFIX: &str = "view-source:";
    let prefix = trimmed.get(..PREFIX.len())?;
    if !prefix.eq_ignore_ascii_case(PREFIX) {
        return None;
    }
    let inner = trimmed[PREFIX.len()..].trim();
    let parsed = Url::parse(inner).ok()?;
    if matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some() {
        Some(format!("view-source:{parsed}"))
    } else {
        None
    }
}

fn looks_like_filename(authority: &str) -> bool {
    let Some((stem, ext)) = authority.rsplit_once('.') else {
        return false;
    };
    if stem.is_empty() || ext.is_empty() {
        return false;
    }
    let ext_lower = ext.to_ascii_lowercase();
    COMMON_FILE_EXTENSIONS.contains(&ext_lower.as_str())
}

fn is_single_label_hostname(host: &str) -> bool {
    !host.is_empty()
        && !host.contains('.')
        && !host.starts_with('-')
        && !host.ends_with('-')
        && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !host.bytes().all(|b| b.is_ascii_digit())
}

pub fn extract_domain(url_str: &str) -> Option<String> {
    let parsed = Url::parse(url_str.trim()).ok()?;
    match parsed.scheme() {
        "http" | "https" => parsed
            .host_str()
            .map(|h| h.trim_end_matches('.').to_ascii_lowercase())
            .filter(|h| !h.is_empty()),
        _ => None,
    }
}

/// Returns `true` only for local `file://` URLs (empty host or `localhost`, never remote SMB/UNC).
fn is_safe_local_file_parsed(parsed: &Url) -> bool {
    if parsed.scheme() != "file" {
        return false;
    }
    let host_ok = parsed
        .host_str()
        .is_none_or(|h| h.is_empty() || h.eq_ignore_ascii_case("localhost"));
    if !host_ok {
        return false;
    }
    if let Ok(path) = parsed.to_file_path() {
        let s = path.to_string_lossy();
        if s.starts_with("\\\\") || s.starts_with("//") {
            return false;
        }
    } else if parsed.path().starts_with("//") || parsed.path().contains('\\') {
        return false;
    }
    true
}

/// Returns `true` only for local `file://` URL strings (never remote SMB/UNC paths).
pub fn is_safe_local_file_url(raw: &str) -> bool {
    Url::parse(raw.trim())
        .map(|parsed| is_safe_local_file_parsed(&parsed))
        .unwrap_or(false)
}

/// Validates and normalizes an `http://` or `https://` URL with a non-empty host.
pub fn validate_http_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return None;
    }
    let parsed = Url::parse(trimmed).ok()?;
    if matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some_and(|h| !h.is_empty())
    {
        Some(parsed.into())
    } else {
        None
    }
}

fn should_guard_bare_userinfo(userinfo: &str, host_part: &str, rest: &str) -> bool {
    if userinfo.contains(':') {
        return true;
    }
    if !rest.is_empty() || host_part.contains(':') {
        return true;
    }
    if host_part.eq_ignore_ascii_case("localhost")
        || host_part.parse::<Ipv4Addr>().is_ok()
        || host_part.starts_with('[')
    {
        return true;
    }
    looks_like_secret_token(userinfo)
}

fn looks_like_secret_token(userinfo: &str) -> bool {
    let lower = userinfo.to_ascii_lowercase();
    const TOKEN_PREFIXES: &[&str] = &[
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "glpat-",
        "sk-",
        "sk_",
        "pk_",
        "xoxb-",
        "xoxp-",
        "xoxa-",
        "akia",
        "eyj",
        "pat_",
        "tok_",
        "token",
        "secret",
        "bearer",
        "apikey",
        "api_key",
        "api-key",
    ];
    if TOKEN_PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return true;
    }
    if userinfo.len() >= 16 {
        let has_alpha = userinfo.bytes().any(|b| b.is_ascii_alphabetic());
        let has_digit = userinfo.bytes().any(|b| b.is_ascii_digit());
        if has_alpha && has_digit {
            return true;
        }
    }
    false
}

fn is_latin_char(ch: char) -> bool {
    matches!(
        ch,
        'A'..='Z'
            | 'a'..='z'
            | '\u{00C0}'..='\u{00D6}'
            | '\u{00D8}'..='\u{00F6}'
            | '\u{00F8}'..='\u{024F}'
            | '\u{1E00}'..='\u{1EFF}'
    )
}

fn is_cyrillic_char(ch: char) -> bool {
    matches!(ch, '\u{0400}'..='\u{052F}' | '\u{2DE0}'..='\u{2DFF}' | '\u{A640}'..='\u{A69F}')
}

fn is_greek_char(ch: char) -> bool {
    matches!(ch, '\u{0370}'..='\u{03FF}' | '\u{1F00}'..='\u{1FFF}')
}

/// Returns `true` when an IDN label mixes Latin with Cyrillic or Greek characters
/// (classic visual homograph / spoofing pattern such as `pаypal.com`).
pub fn is_mixed_script_homograph(label: &str) -> bool {
    let mut has_latin = false;
    let mut has_cyrillic_or_greek = false;
    for ch in label.chars() {
        if is_latin_char(ch) {
            has_latin = true;
        } else if is_cyrillic_char(ch) || is_greek_char(ch) {
            has_cyrillic_or_greek = true;
        }
        if has_latin && has_cyrillic_or_greek {
            return true;
        }
    }
    false
}

/// Decodes a single RFC 3492 punycode label body (the part after `xn--`).
fn decode_punycode_body(input: &str) -> Option<String> {
    const BASE: u32 = 36;
    const TMIN: u32 = 1;
    const TMAX: u32 = 26;
    const SKEW: u32 = 38;
    const DAMP: u32 = 700;
    const INITIAL_BIAS: u32 = 72;
    const INITIAL_N: u32 = 128;

    let bytes = input.as_bytes();
    let delim = bytes.iter().rposition(|&b| b == b'-');
    let mut output: Vec<char> = Vec::new();
    let mut idx = 0usize;
    if let Some(d) = delim {
        for &b in &bytes[..d] {
            if !b.is_ascii() {
                return None;
            }
            output.push(b as char);
        }
        idx = d + 1;
    }

    let mut n = INITIAL_N;
    let mut i: u32 = 0;
    let mut bias = INITIAL_BIAS;

    while idx < bytes.len() {
        let old_i = i;
        let mut w: u32 = 1;
        let mut k = BASE;
        loop {
            if idx >= bytes.len() {
                return None;
            }
            let b = bytes[idx];
            idx += 1;
            let digit = match b {
                b'a'..=b'z' => (b - b'a') as u32,
                b'A'..=b'Z' => (b - b'A') as u32,
                b'0'..=b'9' => (b - b'0') as u32 + 26,
                _ => return None,
            };
            i = i.checked_add(digit.checked_mul(w)?)?;
            let t = if k <= bias {
                TMIN
            } else if k >= bias + TMAX {
                TMAX
            } else {
                k - bias
            };
            if digit < t {
                break;
            }
            w = w.checked_mul(BASE - t)?;
            k = k.checked_add(BASE)?;
        }

        let out_len_plus_1 = (output.len() as u32).checked_add(1)?;
        // adapt(i - old_i, out_len_plus_1, old_i == 0)
        let mut delta = i - old_i;
        delta = if old_i == 0 { delta / DAMP } else { delta / 2 };
        delta += delta / out_len_plus_1;
        let mut adapt_k = 0u32;
        while delta > ((BASE - TMIN) * TMAX) / 2 {
            delta /= BASE - TMIN;
            adapt_k += BASE;
        }
        bias = adapt_k + (((BASE - TMIN + 1) * delta) / (delta + SKEW));

        n = n.checked_add(i / out_len_plus_1)?;
        i %= out_len_plus_1;
        let ch = char::from_u32(n)?;
        output.insert(i as usize, ch);
        i = i.checked_add(1)?;
    }

    Some(output.into_iter().collect())
}

fn has_cyrillic_or_greek(label: &str) -> bool {
    label
        .chars()
        .any(|ch| is_cyrillic_char(ch) || is_greek_char(ch))
}

fn has_unsafe_idn_chars(label: &str) -> bool {
    label.chars().any(|ch| {
        ch.is_control()
            || ch.is_whitespace()
            || matches!(
                ch,
                '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2066}'..='\u{2069}'
                    | '/'
                    | '\\'
                    | '@'
                    | '.'
                    | '?'
                    | '#'
                    | ':'
            )
    })
}

/// Formats a hostname safely for display: preserves ASCII and safe Latin/same-script Unicode IDN
/// labels, but forces punycode (`xn--...`) for mixed-script labels, Cyrillic/Greek labels under an
/// ASCII Latin TLD (single-script `.com` homographs such as `xn--80ak6aa92e.com`), and any decoded
/// label containing control, bidi, zero-width, whitespace, or URL-separator characters.
pub fn safe_display_host(host: &str) -> String {
    let trimmed = host.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let tld = trimmed
        .trim_end_matches('.')
        .rsplit('.')
        .next()
        .unwrap_or("");
    let tld_is_ascii_latin = !tld.is_empty()
        && !(tld.len() > 4 && tld.as_bytes()[..4].eq_ignore_ascii_case(b"xn--"))
        && tld.bytes().all(|b| b.is_ascii_alphabetic());

    trimmed
        .split('.')
        .map(|label| {
            if label.len() > 4 && label.as_bytes()[..4].eq_ignore_ascii_case(b"xn--") {
                if let Some(decoded) = decode_punycode_body(&label[4..]) {
                    if !decoded.is_empty()
                        && !is_mixed_script_homograph(&decoded)
                        && !has_unsafe_idn_chars(&decoded)
                        && !(tld_is_ascii_latin && has_cyrillic_or_greek(&decoded))
                    {
                        return decoded;
                    }
                }
                label.to_ascii_lowercase()
            } else if is_mixed_script_homograph(label)
                || has_unsafe_idn_chars(label)
                || (tld_is_ascii_latin && has_cyrillic_or_greek(label))
            {
                url::Host::parse(label)
                    .map(|h| h.to_string())
                    .unwrap_or_else(|_| label.to_string())
            } else {
                label.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(".")
}

/// Formats an HTTP(S) URL safely for the address bar display:
/// - strips `user:pass@` userinfo so `https://trusted.com@evil.com` cannot spoof origin,
/// - applies mixed-script IDN homograph protection (keeps `xn--...` punycode when mixed).
pub fn format_display_url(raw_url: &str) -> String {
    let trimmed = raw_url.trim();
    let Ok(mut parsed) = Url::parse(trimmed) else {
        return raw_url.to_string();
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return raw_url.to_string();
    }
    let _ = parsed.set_username("");
    let _ = parsed.set_password(None);
    let ascii_serialized = parsed.to_string();
    let Some(ascii_host) = parsed.host_str() else {
        return ascii_serialized;
    };
    let display_host = safe_display_host(ascii_host);
    if display_host == ascii_host {
        return ascii_serialized;
    }
    let scheme_prefix = format!("{}://", parsed.scheme());
    if let Some(after_scheme) = ascii_serialized.strip_prefix(&scheme_prefix) {
        if let Some(rest) = after_scheme.strip_prefix(ascii_host) {
            return format!("{scheme_prefix}{display_host}{rest}");
        }
    }
    ascii_serialized
}

fn resolve_authority_to_url(authority: &str, full_input: &str) -> Option<String> {
    if authority.starts_with('[') {
        let close = authority.find(']')?;
        let rest = &authority[close + 1..];
        if !rest.is_empty() {
            let port_str = rest.strip_prefix(':')?;
            if !is_valid_port(port_str) {
                return None;
            }
        }
        return Some(format!("http://{full_input}"));
    }

    let (host, has_explicit_port) = if let Some((h, port_str)) = authority.split_once(':') {
        if !is_valid_port(port_str) {
            return None;
        }
        (h, true)
    } else {
        (authority, false)
    };

    if host.eq_ignore_ascii_case("localhost")
        || host.parse::<Ipv4Addr>().is_ok()
        || (has_explicit_port && is_single_label_hostname(host))
    {
        Some(format!("http://{full_input}"))
    } else if is_plausible_domain(host) {
        Some(format!("https://{full_input}"))
    } else {
        None
    }
}

fn is_valid_port(port_str: &str) -> bool {
    !port_str.is_empty()
        && port_str.bytes().all(|b| b.is_ascii_digit())
        && port_str.parse::<u16>().is_ok_and(|p| p > 0)
}

fn is_plausible_domain(host: &str) -> bool {
    if host.is_empty() || host.starts_with('.') || host.ends_with('.') || host.contains("..") {
        return false;
    }

    let mut labels = host.split('.');
    let Some(first) = labels.next() else {
        return false;
    };
    let rest: Vec<&str> = labels.collect();
    if rest.is_empty() {
        return false;
    }

    let all_labels = std::iter::once(first).chain(rest.iter().copied());
    for label in all_labels {
        if label.is_empty()
            || label.starts_with('-')
            || label.ends_with('-')
            || !label.chars().all(|c| c.is_alphanumeric() || c == '-')
        {
            return false;
        }
    }

    let tld = rest[rest.len() - 1];
    let is_punycode_tld = tld.len() > 4
        && tld.as_bytes()[..4].eq_ignore_ascii_case(b"xn--")
        && tld.as_bytes()[4..]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'-');
    let is_alpha_tld = tld.chars().count() >= 2 && tld.chars().all(|c| c.is_alphabetic());

    is_punycode_tld || is_alpha_tld
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_bare_domains_and_explicit_urls() {
        assert_eq!(
            resolve_omnibox("youtube.com", SearchEngine::Google),
            "https://youtube.com/"
        );
        assert_eq!(
            resolve_omnibox("labs.google/fx/tools/flow", SearchEngine::Google),
            "https://labs.google/fx/tools/flow"
        );
        assert_eq!(
            resolve_omnibox("https://youtube.com/watch?v=dQw4w9WgXcQ", SearchEngine::Google),
            "https://youtube.com/watch?v=dQw4w9WgXcQ"
        );
        assert_eq!(
            resolve_omnibox("http://example.org/test?a=1", SearchEngine::Google),
            "http://example.org/test?a=1"
        );
    }

    #[test]
    fn resolves_localhost_and_ipv4_to_http() {
        assert_eq!(
            resolve_omnibox("localhost:3000/app", SearchEngine::Google),
            "http://localhost:3000/app"
        );
        assert_eq!(
            resolve_omnibox("localhost", SearchEngine::Google),
            "http://localhost/"
        );
        assert_eq!(
            resolve_omnibox("127.0.0.1:8080", SearchEngine::Google),
            "http://127.0.0.1:8080/"
        );
        assert_eq!(
            resolve_omnibox("192.168.1.1/login", SearchEngine::Google),
            "http://192.168.1.1/login"
        );
    }

    #[test]
    fn resolves_empty_and_about_blank() {
        assert_eq!(resolve_omnibox("", SearchEngine::Google), "about:blank");
        assert_eq!(
            resolve_omnibox("   \t\n ", SearchEngine::Google),
            "about:blank"
        );
        assert_eq!(
            resolve_omnibox("about:blank", SearchEngine::Google),
            "about:blank"
        );
        assert_eq!(
            resolve_omnibox("  ABOUT:BLANK  ", SearchEngine::Google),
            "about:blank"
        );
        assert_eq!(
            resolve_omnibox("anvil://home", SearchEngine::Google),
            HOME_PAGE_URL
        );
        assert_eq!(
            resolve_omnibox("  ANVIL://HOME  ", SearchEngine::Google),
            HOME_PAGE_URL
        );
        assert_eq!(extract_domain(HOME_PAGE_URL), None);
    }

    #[test]
    fn routes_turkish_and_plain_queries_to_search() {
        let res = resolve_omnibox("şekerleme tarifi", SearchEngine::Google);
        assert!(res.starts_with("https://www.google.com/search?q="));
        assert!(res.contains("%C5%9Fekerleme"));
        assert!(!res.contains('ş'));

        let single = resolve_omnibox("rust", SearchEngine::DuckDuckGo);
        assert_eq!(single, "https://duckduckgo.com/?q=rust");

        let decimal = resolve_omnibox("1.5", SearchEngine::Google);
        assert!(decimal.starts_with("https://www.google.com/search?q="));
    }

    use crate::config::{
        CRASH_PAGE_URL, DOWNLOADS_PAGE_URL, HISTORY_PAGE_URL, HOME_PAGE_URL, PASSWORDS_PAGE_URL,
        SETTINGS_PAGE_URL,
    };

    #[test]
    fn routes_unsafe_schemes_to_search_instead_of_executing() {
        for payload in [
            "javascript:alert(1)",
            "JAVASCRIPT:alert(document.cookie)",
            "vbscript:msgbox(1)",
            "data:text/html,<script>alert(1)</script>",
            "blob:https://example.com/123",
            "view-source:javascript:alert(1)",
            "view-source:file:///C:/Windows/System32",
        ] {
            let resolved = resolve_omnibox(payload, SearchEngine::Google);
            assert!(
                resolved.starts_with("https://www.google.com/search?q="),
                "payload {payload:?} resolved unexpectedly to {resolved:?}"
            );
        }
    }

    #[test]
    fn supports_internal_routes_file_and_view_source() {
        for route in [
            HOME_PAGE_URL,
            SETTINGS_PAGE_URL,
            PASSWORDS_PAGE_URL,
            HISTORY_PAGE_URL,
            DOWNLOADS_PAGE_URL,
            CRASH_PAGE_URL,
        ] {
            assert!(is_internal_url(route));
            assert_eq!(
                resolve_omnibox(&format!("  {}  ", route.to_ascii_uppercase()), SearchEngine::Google),
                route
            );
        }
        assert!(!is_internal_url("anvil://unknown"));
        assert_eq!(
            resolve_omnibox("file:///C:/Windows/System32", SearchEngine::Google),
            "file:///C:/Windows/System32"
        );
        assert_eq!(
            resolve_omnibox("view-source:https://example.com/page", SearchEngine::Google),
            "view-source:https://example.com/page"
        );
        assert_eq!(
            resolve_omnibox("VIEW-SOURCE:http://localhost:3000/app", SearchEngine::Google),
            "view-source:http://localhost:3000/app"
        );
    }

    #[test]
    fn protects_credentials_recognizes_filenames_lan_ports_bangs_and_custom_search() {
        // Scheme-less user:pass@host NEVER leaks to search engine.
        let cred = resolve_omnibox("admin:supersecret@example.com/panel", SearchEngine::Google);
        assert!(!cred.contains("supersecret"), "credential leaked: {cred}");
        assert!(!cred.contains("google.com/search"), "credential sent to search: {cred}");
        assert_eq!(cred, "https://example.com/panel");

        let cred_lan = resolve_omnibox("root:toor@nas:8080/ui", SearchEngine::Google);
        assert!(!cred_lan.contains("toor"));
        assert_eq!(cred_lan, "http://nas:8080/ui");

        let cred_single = resolve_omnibox("user:pass@intranet", SearchEngine::Google);
        assert!(!cred_single.contains("pass"));
        assert_eq!(cred_single, "https://intranet/");

        // Common filenames route to search instead of bogus domains.
        for filename in [
            "README.md",
            "main.rs",
            "config.json",
            "Cargo.toml",
            "index.html",
            "style.css",
            "app.ts",
            "notes.txt",
            "photo.png",
            "data.csv",
            "script.py",
            "setup.exe",
        ] {
            let res = resolve_omnibox(filename, SearchEngine::Google);
            assert!(
                res.starts_with("https://www.google.com/search?q="),
                "expected search for filename {filename:?}, got {res:?}"
            );
        }

        // LAN single-label host:port resolves to http://.
        assert_eq!(
            resolve_omnibox("devbox:3000", SearchEngine::Google),
            "http://devbox:3000/"
        );
        assert_eq!(
            resolve_omnibox("nas:8080/ui", SearchEngine::Google),
            "http://nas:8080/ui"
        );
        assert_eq!(
            resolve_omnibox("myserver:5173", SearchEngine::Google),
            "http://myserver:5173/"
        );

        // Quick search bangs.
        assert_eq!(
            resolve_omnibox("!g rust lang", SearchEngine::DuckDuckGo),
            "https://www.google.com/search?q=rust+lang"
        );
        assert_eq!(
            resolve_omnibox("!ddg anvil", SearchEngine::Google),
            "https://duckduckgo.com/?q=anvil"
        );
        assert_eq!(
            resolve_omnibox("!d anvil browser", SearchEngine::Google),
            "https://duckduckgo.com/?q=anvil+browser"
        );
        assert_eq!(
            resolve_omnibox("!D rust", SearchEngine::Google),
            "https://duckduckgo.com/?q=rust"
        );
        assert_eq!(
            resolve_omnibox("!y istanbul hava", SearchEngine::Google),
            "https://yandex.com/search/?text=istanbul+hava"
        );
        assert_eq!(
            resolve_omnibox("!Y rust", SearchEngine::Google),
            "https://yandex.com/search/?text=rust"
        );
        assert_eq!(
            resolve_omnibox("!b windows", SearchEngine::Google),
            "https://www.bing.com/search?q=windows"
        );
        assert_eq!(
            resolve_omnibox("!br privacy", SearchEngine::Google),
            "https://search.brave.com/search?q=privacy"
        );
        assert_eq!(
            resolve_omnibox("!yt lo-fi", SearchEngine::Google),
            "https://www.youtube.com/results?search_query=lo-fi"
        );
        assert_eq!(
            resolve_omnibox("!gh rust", SearchEngine::Google),
            "https://github.com/search?q=rust&type=repositories"
        );
        assert_eq!(
            resolve_omnibox("!w İstanbul", SearchEngine::Google),
            "https://tr.wikipedia.org/w/index.php?search=%C4%B0stanbul"
        );

        // Custom search engine template.
        assert_eq!(
            resolve_omnibox_with_custom(
                "merhaba dünya",
                SearchEngine::Google,
                Some("https://kagi.com/search?q={query}")
            ),
            "https://kagi.com/search?q=merhaba+d%C3%BCnya"
        );
        assert_eq!(
            resolve_omnibox_with_custom(
                "merhaba",
                SearchEngine::DuckDuckGo,
                Some("javascript:alert({query})")
            ),
            "https://duckduckgo.com/?q=merhaba"
        );
    }

    #[test]
    fn extract_domain_normalizes_lowercase_and_strips_port() {
        assert_eq!(
            extract_domain("https://LABS.GOOGLE:443/fx/tools/flow?x=1"),
            Some("labs.google".to_string())
        );
        assert_eq!(
            extract_domain("http://localhost:3000/app"),
            Some("localhost".to_string())
        );
        assert_eq!(
            extract_domain("http://127.0.0.1:8080"),
            Some("127.0.0.1".to_string())
        );
        assert_eq!(extract_domain("about:blank"), None);
        assert_eq!(extract_domain("javascript:alert(1)"), None);
        assert_eq!(extract_domain("not a url"), None);
        assert_eq!(
            extract_domain("https://labs.google./fx/tools/flow"),
            Some("labs.google".to_string())
        );
        assert_eq!(extract_domain("https://./foo"), None);
    }

    #[test]
    fn non_ascii_tlds_do_not_panic() {
        for input in ["a.müşteri", "a.sığır", "a.aşıı", "a.caféé", "a.日本"] {
            let resolved = resolve_omnibox(input, SearchEngine::Google);
            assert!(
                resolved.starts_with("https://"),
                "expected valid https URL for {input:?}, got {resolved:?}"
            );
        }
        assert_eq!(
            resolve_omnibox("example.xn--p1ai", SearchEngine::Google),
            "https://example.xn--p1ai/"
        );
    }

    #[test]
    fn scheme_delimiter_in_path_or_query_preserves_bare_domain() {
        assert_eq!(
            resolve_omnibox(
                "web.archive.org/web/2020/https://example.com",
                SearchEngine::Google
            ),
            "https://web.archive.org/web/2020/https://example.com"
        );
        assert_eq!(
            resolve_omnibox(
                "translate.google.com/?url=https://example.com",
                SearchEngine::Google
            ),
            "https://translate.google.com/?url=https://example.com"
        );
    }

    #[test]
    fn wave2_omnibox_rejects_remote_file_guards_bare_tokens_strips_userinfo_and_guards_idn() {
        // Remote file:// SMB/UNC hosts must NOT navigate as file://
        for remote_file in [
            "file://evil-server/share/payload.html",
            "file://192.168.1.50/c$/secret.txt",
        ] {
            let res = resolve_omnibox(remote_file, SearchEngine::Google);
            assert!(
                !res.starts_with("file://"),
                "remote file URL should not pass through: {remote_file} -> {res}"
            );
        }
        // Local file:/// and file://localhost/ remain allowed.
        assert_eq!(
            resolve_omnibox("file://localhost/C:/docs/index.html", SearchEngine::Google),
            "file:///C:/docs/index.html"
        );

        // Bare credential-like token@host (without ':') must NEVER leak to search engine.
        for secret_input in [
            "ghp_1234567890abcdef@github.com",
            "secret_token@internal.corp/api",
            "tok_abcdef1234567890@example.com",
            "myapikey@nas:8080/panel",
            "access12345678901234@localhost",
        ] {
            let res = resolve_omnibox(secret_input, SearchEngine::Google);
            assert!(
                !res.contains("google.com/search"),
                "token leaked to search: {secret_input} -> {res}"
            );
            assert!(
                !res.contains('@'),
                "userinfo must be stripped: {secret_input} -> {res}"
            );
        }

        // Display URL strips user:pass@ spoofing.
        assert_eq!(
            format_display_url("https://trusted.com:443@evil.com/login?a=1"),
            "https://evil.com/login?a=1"
        );
        assert_eq!(
            format_display_url("https://bank.com@phish.example/"),
            "https://phish.example/"
        );

        // Mixed-script IDN homograph (Latin + Cyrillic 'а' U+0430) stays punycode!
        let spoofy = "p\u{0430}ypal.com";
        assert!(is_mixed_script_homograph("p\u{0430}ypal"));
        let spoofy_url = Url::parse(&format!("https://{spoofy}/login")).unwrap();
        let displayed = format_display_url(spoofy_url.as_str());
        assert!(
            displayed.contains("xn--"),
            "mixed-script IDN must remain punycode, got {displayed}"
        );
        assert!(
            !displayed.contains('\u{0430}'),
            "mixed-script Cyrillic char must not be shown, got {displayed}"
        );

        // Mixed Latin + Greek ('ο' U+03BF) also stays punycode.
        assert!(is_mixed_script_homograph("g\u{03BF}ogle"));
        assert!(safe_display_host("g\u{03BF}ogle.com").starts_with("xn--"));

        // Legitimate single-script Turkish IDN displays cleanly.
        assert!(!is_mixed_script_homograph("türkçe"));
        let tr_url = Url::parse("https://türkçe.example/sayfa").unwrap();
        let tr_display = format_display_url(tr_url.as_str());
        assert_eq!(tr_display, "https://türkçe.example/sayfa");

        // Single-script Cyrillic homograph under ASCII Latin TLD (`xn--80ak6aa92e.com` = `аррӏе.com`)
        // must stay punycode.
        assert_eq!(
            safe_display_host("xn--80ak6aa92e.com"),
            "xn--80ak6aa92e.com"
        );
        assert_eq!(
            format_display_url("https://xn--80ak6aa92e.com/signin"),
            "https://xn--80ak6aa92e.com/signin"
        );
        // Single-script Greek label under `.com` also stays punycode.
        let greek_host = url::Host::parse("αβγ.com").unwrap().to_string();
        assert_eq!(safe_display_host(&greek_host), greek_host);
        // Cyrillic label under non-ASCII Cyrillic TLD (`xn--80aswg.xn--p1ai` = `сайт.рф`) still displays.
        assert_eq!(safe_display_host("xn--80aswg.xn--p1ai"), "сайт.рф");

        // Decoded punycode containing bidi overrides, zero-width chars, or URL separators stays punycode.
        assert!(has_unsafe_idn_chars("a\u{200B}b"));
        assert!(has_unsafe_idn_chars("a\u{202E}b"));
        assert!(has_unsafe_idn_chars("a\u{2066}b"));
        assert!(has_unsafe_idn_chars("evil.com/x"));
        assert!(has_unsafe_idn_chars("user@evil"));
        assert!(has_unsafe_idn_chars("a b"));
        // Punycode for "a\u{200B}" ("a-qgn"), "a\u{202E}" ("a-qin"), and "a/b\u{00E9}" ("a/b-dma")
        // must decode to unsafe chars and stay punycode in safe_display_host.
        assert_eq!(decode_punycode_body("a-qgn").as_deref(), Some("a\u{200B}"));
        assert_eq!(decode_punycode_body("a-qin").as_deref(), Some("a\u{202E}"));
        assert_eq!(safe_display_host("xn--a-qgn.example"), "xn--a-qgn.example");
        assert_eq!(safe_display_host("xn--a-qin.example"), "xn--a-qin.example");
        assert_eq!(
            safe_display_host("xn--a/b-dma.example"),
            "xn--a/b-dma.example"
        );
    }
}
