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

/// Strips well-known marketing and tracking query parameters from `http://` and `https://`
/// URLs while preserving all legitimate query parameters and `#fragment`. Non-HTTP(S) inputs
/// and URLs without tracking parameters are returned unchanged.
pub fn strip_tracking_params(raw_url: &str) -> String {
    let trimmed = raw_url.trim();
    let Ok(mut parsed) = Url::parse(trimmed) else {
        return raw_url.to_string();
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return raw_url.to_string();
    }
    if parsed.query().is_none() {
        return raw_url.to_string();
    }
    let mut original_count = 0usize;
    let mut kept: Vec<(String, String)> = Vec::new();
    for (k, v) in parsed.query_pairs() {
        original_count += 1;
        if !is_tracking_query_param(&k) {
            kept.push((k.into_owned(), v.into_owned()));
        }
    }
    if kept.len() == original_count {
        return raw_url.to_string();
    }
    if kept.is_empty() {
        parsed.set_query(None);
    } else {
        parsed.query_pairs_mut().clear().extend_pairs(kept);
    }
    parsed.into()
}

fn is_tracking_query_param(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    if lower.starts_with("utm_") {
        return true;
    }
    matches!(
        lower.as_str(),
        "fbclid"
            | "gclid"
            | "dclid"
            | "gbraid"
            | "wbraid"
            | "msclkid"
            | "mc_cid"
            | "mc_eid"
            | "igshid"
            | "si"
            | "yclid"
            | "spm"
            | "ref_src"
            | "ref_url"
            | "_hsenc"
            | "_hsmi"
            | "mkt_tok"
    )
}

const SEARCH_BANG_CATALOG: &[(&str, &str, &str)] = &[
    ("!g", "Google", "Google ile ara"),
    ("!d", "DuckDuckGo", "DuckDuckGo ile ara"),
    ("!y", "Yandex", "Yandex ile ara"),
    ("!b", "Bing", "Bing ile ara"),
    ("!br", "Brave", "Brave Search ile ara"),
    ("!yt", "YouTube", "YouTube'da video ara"),
    ("!gh", "GitHub", "GitHub depolarında ara"),
    ("!w", "Wikipedia", "Vikipedi'de ara"),
];

/// Returns matching quick search bangs `(bang, engine_name, description)` when the omnibox
/// input starts with `'!'`.
pub fn matching_search_bangs(raw: &str) -> Vec<(&'static str, &'static str, &'static str)> {
    let trimmed = raw.trim_start();
    if !trimmed.starts_with('!') {
        return Vec::new();
    }
    if let Some((token, _)) = trimmed.split_once(char::is_whitespace) {
        let lower = token.to_ascii_lowercase();
        SEARCH_BANG_CATALOG
            .iter()
            .copied()
            .filter(|&(bang, _, _)| bang == lower || (bang == "!d" && lower == "!ddg"))
            .collect()
    } else {
        let lower = trimmed.to_ascii_lowercase();
        SEARCH_BANG_CATALOG
            .iter()
            .copied()
            .filter(|&(bang, _, _)| {
                bang.starts_with(&lower) || (bang == "!d" && "!ddg".starts_with(&lower) && lower.len() >= 2)
            })
            .collect()
    }
}

/// Evaluates safe, zero-network omnibox arithmetic expressions, percentage calculations, and
/// common unit conversions, returning `Some((formatted_result, expression_label))`.
/// Never triggers on bare numbers, IP addresses, or URLs.
pub fn evaluate_omnibox_calc(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 256 {
        return None;
    }
    if trimmed.contains("://") || trimmed.starts_with('!') {
        return None;
    }

    if let Some(conv) = try_eval_unit_conversion(trimmed) {
        return Some(conv);
    }

    if let Some(pct_of) = try_eval_percent_of(trimmed) {
        return Some(pct_of);
    }

    let tokens = tokenize_calc(trimmed)?;
    let mut parser = CalcParser::new(&tokens);
    let val = parser.parse_expr(0)?;
    if parser.pos != tokens.len() || !parser.has_operator || !val.is_finite() {
        return None;
    }
    Some((format_calc_number(val, 8), trimmed.to_string()))
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum CalcToken {
    Num(f64),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Percent,
    LParen,
    RParen,
}

fn tokenize_calc(input: &str) -> Option<Vec<CalcToken>> {
    let chars: Vec<char> = input.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        if ch.is_ascii_digit() || ch == '.' || ch == ',' {
            let start = i;
            let mut dot_count = 0usize;
            let mut comma_count = 0usize;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.' || chars[i] == ',')
            {
                if chars[i] == '.' {
                    dot_count += 1;
                } else if chars[i] == ',' {
                    comma_count += 1;
                }
                i += 1;
            }
            if dot_count + comma_count > 1 {
                return None;
            }
            let slice: String = chars[start..i]
                .iter()
                .map(|&c| if c == ',' { '.' } else { c })
                .collect();
            if slice == "." {
                return None;
            }
            let num = slice.parse::<f64>().ok()?;
            if !num.is_finite() {
                return None;
            }
            out.push(CalcToken::Num(num));
            continue;
        }
        let tok = match ch {
            '+' => CalcToken::Plus,
            '-' | '−' => CalcToken::Minus,
            '*' | '×' => CalcToken::Star,
            '/' | '÷' => CalcToken::Slash,
            '^' => CalcToken::Caret,
            '%' => CalcToken::Percent,
            '(' => CalcToken::LParen,
            ')' => CalcToken::RParen,
            _ => return None,
        };
        out.push(tok);
        i += 1;
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

struct CalcParser<'a> {
    tokens: &'a [CalcToken],
    pos: usize,
    has_operator: bool,
}

impl<'a> CalcParser<'a> {
    const MAX_DEPTH: usize = 32;

    fn new(tokens: &'a [CalcToken]) -> Self {
        Self {
            tokens,
            pos: 0,
            has_operator: false,
        }
    }

    fn peek(&self) -> Option<CalcToken> {
        self.tokens.get(self.pos).copied()
    }

    fn peek_next(&self) -> Option<CalcToken> {
        self.tokens.get(self.pos + 1).copied()
    }

    fn parse_expr(&mut self, depth: usize) -> Option<f64> {
        if depth > Self::MAX_DEPTH {
            return None;
        }
        let (mut lhs, lhs_pct) = self.parse_term(depth + 1)?;
        if lhs_pct {
            lhs /= 100.0;
        }
        loop {
            match self.peek() {
                Some(CalcToken::Plus) => {
                    self.pos += 1;
                    self.has_operator = true;
                    let (rhs, rhs_pct) = self.parse_term(depth + 1)?;
                    lhs = if rhs_pct {
                        lhs + lhs * (rhs / 100.0)
                    } else {
                        lhs + rhs
                    };
                }
                Some(CalcToken::Minus) => {
                    self.pos += 1;
                    self.has_operator = true;
                    let (rhs, rhs_pct) = self.parse_term(depth + 1)?;
                    lhs = if rhs_pct {
                        lhs - lhs * (rhs / 100.0)
                    } else {
                        lhs - rhs
                    };
                }
                _ => break,
            }
            if !lhs.is_finite() {
                return None;
            }
        }
        Some(lhs)
    }

    fn parse_term(&mut self, depth: usize) -> Option<(f64, bool)> {
        if depth > Self::MAX_DEPTH {
            return None;
        }
        let (mut val, mut is_pct) = self.parse_power(depth + 1)?;
        loop {
            match self.peek() {
                Some(CalcToken::Star) => {
                    self.pos += 1;
                    self.has_operator = true;
                    if is_pct {
                        val /= 100.0;
                        is_pct = false;
                    }
                    let (rhs, rhs_pct) = self.parse_power(depth + 1)?;
                    let eff_rhs = if rhs_pct { rhs / 100.0 } else { rhs };
                    val *= eff_rhs;
                }
                Some(CalcToken::Slash) => {
                    self.pos += 1;
                    self.has_operator = true;
                    if is_pct {
                        val /= 100.0;
                        is_pct = false;
                    }
                    let (rhs, rhs_pct) = self.parse_power(depth + 1)?;
                    let eff_rhs = if rhs_pct { rhs / 100.0 } else { rhs };
                    if eff_rhs == 0.0 {
                        return None;
                    }
                    val /= eff_rhs;
                }
                Some(CalcToken::Percent) if matches!(self.peek_next(), Some(CalcToken::Num(_) | CalcToken::LParen)) => {
                    self.pos += 1;
                    self.has_operator = true;
                    if is_pct {
                        val /= 100.0;
                        is_pct = false;
                    }
                    let (rhs, rhs_pct) = self.parse_power(depth + 1)?;
                    let eff_rhs = if rhs_pct { rhs / 100.0 } else { rhs };
                    if eff_rhs == 0.0 {
                        return None;
                    }
                    val %= eff_rhs;
                }
                _ => break,
            }
            if !val.is_finite() {
                return None;
            }
        }
        Some((val, is_pct))
    }

    fn parse_power(&mut self, depth: usize) -> Option<(f64, bool)> {
        if depth > Self::MAX_DEPTH {
            return None;
        }
        let (base, base_pct) = self.parse_unary(depth + 1)?;
        if matches!(self.peek(), Some(CalcToken::Caret)) {
            self.pos += 1;
            self.has_operator = true;
            let eff_base = if base_pct { base / 100.0 } else { base };
            let (exp, exp_pct) = self.parse_power(depth + 1)?;
            let eff_exp = if exp_pct { exp / 100.0 } else { exp };
            if eff_exp.abs() > 1000.0 {
                return None;
            }
            let res = eff_base.powf(eff_exp);
            if !res.is_finite() {
                return None;
            }
            return Some((res, false));
        }
        Some((base, base_pct))
    }

    fn parse_unary(&mut self, depth: usize) -> Option<(f64, bool)> {
        if depth > Self::MAX_DEPTH {
            return None;
        }
        match self.peek() {
            Some(CalcToken::Plus) => {
                self.pos += 1;
                self.parse_unary(depth + 1)
            }
            Some(CalcToken::Minus) => {
                self.pos += 1;
                let (v, pct) = self.parse_unary(depth + 1)?;
                Some((-v, pct))
            }
            _ => self.parse_postfix(depth + 1),
        }
    }

    fn parse_postfix(&mut self, depth: usize) -> Option<(f64, bool)> {
        let val = self.parse_primary(depth + 1)?;
        if matches!(self.peek(), Some(CalcToken::Percent))
            && !matches!(self.peek_next(), Some(CalcToken::Num(_) | CalcToken::LParen))
        {
            self.pos += 1;
            self.has_operator = true;
            return Some((val, true));
        }
        Some((val, false))
    }

    fn parse_primary(&mut self, depth: usize) -> Option<f64> {
        if depth > Self::MAX_DEPTH {
            return None;
        }
        match self.peek()? {
            CalcToken::Num(n) => {
                self.pos += 1;
                Some(n)
            }
            CalcToken::LParen => {
                self.pos += 1;
                let val = self.parse_expr(depth + 1)?;
                if !matches!(self.peek(), Some(CalcToken::RParen)) {
                    return None;
                }
                self.pos += 1;
                Some(val)
            }
            _ => None,
        }
    }
}

fn try_eval_percent_of(trimmed: &str) -> Option<(String, String)> {
    let lower = trimmed.to_ascii_lowercase();
    let of_pos = lower.find(" of ")?;
    let lhs_raw = trimmed[..of_pos].trim();
    let rhs_raw = trimmed[of_pos + 4..].trim();
    let pct_str = lhs_raw.strip_suffix('%')?.trim();
    let pct = parse_simple_calc_number(pct_str)?;
    let base = eval_sub_expr_or_number(rhs_raw)?;
    let res = base * (pct / 100.0);
    if !res.is_finite() {
        return None;
    }
    Some((
        format_calc_number(res, 8),
        format!("{}% of {}", format_calc_number(pct, 6), rhs_raw),
    ))
}

fn eval_sub_expr_or_number(raw: &str) -> Option<f64> {
    if let Some(n) = parse_simple_calc_number(raw) {
        return Some(n);
    }
    let tokens = tokenize_calc(raw)?;
    let mut parser = CalcParser::new(&tokens);
    let val = parser.parse_expr(0)?;
    if parser.pos == tokens.len() && val.is_finite() {
        Some(val)
    } else {
        None
    }
}

fn parse_simple_calc_number(raw: &str) -> Option<f64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let (sign, rest) = if let Some(r) = s.strip_prefix('-') {
        (-1.0, r.trim())
    } else if let Some(r) = s.strip_prefix('+') {
        (1.0, r.trim())
    } else {
        (1.0, s)
    };
    if rest.is_empty() {
        return None;
    }
    let mut sep_count = 0usize;
    let mut normalized = String::with_capacity(rest.len());
    for ch in rest.chars() {
        if ch.is_ascii_digit() {
            normalized.push(ch);
        } else if ch == '.' || ch == ',' {
            sep_count += 1;
            if sep_count > 1 {
                return None;
            }
            normalized.push('.');
        } else {
            return None;
        }
    }
    if normalized == "." {
        return None;
    }
    let num = normalized.parse::<f64>().ok()?;
    let signed = sign * num;
    signed.is_finite().then_some(signed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnitKind {
    // CSS
    Px,
    Rem,
    Em,
    Pt,
    // Length
    Mm,
    Cm,
    M,
    Km,
    In,
    Ft,
    Yd,
    Mi,
    // Mass
    Mg,
    G,
    Kg,
    Oz,
    Lb,
    // Temperature
    C,
    F,
    K,
    // Data (binary 1024-based)
    Byte,
    Kb,
    Mb,
    Gb,
    Tb,
}

impl UnitKind {
    fn parse(raw: &str) -> Option<Self> {
        let lower = raw.trim().trim_start_matches('°').to_ascii_lowercase();
        match lower.as_str() {
            "px" => Some(Self::Px),
            "rem" => Some(Self::Rem),
            "em" => Some(Self::Em),
            "pt" => Some(Self::Pt),
            "mm" => Some(Self::Mm),
            "cm" => Some(Self::Cm),
            "m" | "meter" | "meters" | "metre" => Some(Self::M),
            "km" => Some(Self::Km),
            "in" | "inch" | "inches" => Some(Self::In),
            "ft" | "foot" | "feet" => Some(Self::Ft),
            "yd" | "yard" | "yards" => Some(Self::Yd),
            "mi" | "mile" | "miles" | "mil" => Some(Self::Mi),
            "mg" => Some(Self::Mg),
            "g" | "gr" | "gram" => Some(Self::G),
            "kg" => Some(Self::Kg),
            "oz" => Some(Self::Oz),
            "lb" | "lbs" => Some(Self::Lb),
            "c" | "celsius" => Some(Self::C),
            "f" | "fahrenheit" => Some(Self::F),
            "k" | "kelvin" => Some(Self::K),
            "b" | "byte" | "bytes" => Some(Self::Byte),
            "kb" => Some(Self::Kb),
            "mb" => Some(Self::Mb),
            "gb" => Some(Self::Gb),
            "tb" => Some(Self::Tb),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Px => "px",
            Self::Rem => "rem",
            Self::Em => "em",
            Self::Pt => "pt",
            Self::Mm => "mm",
            Self::Cm => "cm",
            Self::M => "m",
            Self::Km => "km",
            Self::In => "in",
            Self::Ft => "ft",
            Self::Yd => "yd",
            Self::Mi => "mi",
            Self::Mg => "mg",
            Self::G => "g",
            Self::Kg => "kg",
            Self::Oz => "oz",
            Self::Lb => "lb",
            Self::C => "°C",
            Self::F => "°F",
            Self::K => "K",
            Self::Byte => "B",
            Self::Kb => "KB",
            Self::Mb => "MB",
            Self::Gb => "GB",
            Self::Tb => "TB",
        }
    }

    fn convert(val: f64, from: Self, to: Self) -> Option<f64> {
        if from == to {
            return Some(val);
        }
        // CSS (base: px, 1 rem = 1 em = 16 px, 1 pt = 4/3 px)
        if let (Some(f_px), Some(t_px)) = (from.css_px_factor(), to.css_px_factor()) {
            return Some(val * f_px / t_px);
        }
        // Length (base: meters)
        if let (Some(f_m), Some(t_m)) = (from.length_m_factor(), to.length_m_factor()) {
            return Some(val * f_m / t_m);
        }
        // Mass (base: grams)
        if let (Some(f_g), Some(t_g)) = (from.mass_g_factor(), to.mass_g_factor()) {
            return Some(val * f_g / t_g);
        }
        // Data (base: bytes, 1024-based)
        if let (Some(f_b), Some(t_b)) = (from.data_b_factor(), to.data_b_factor()) {
            return Some(val * f_b / t_b);
        }
        // Temperature
        match (from, to) {
            (Self::C, Self::F) => Some(val * 9.0 / 5.0 + 32.0),
            (Self::F, Self::C) => Some((val - 32.0) * 5.0 / 9.0),
            (Self::C, Self::K) => Some(val + 273.15),
            (Self::K, Self::C) => Some(val - 273.15),
            (Self::F, Self::K) => Some((val - 32.0) * 5.0 / 9.0 + 273.15),
            (Self::K, Self::F) => Some((val - 273.15) * 9.0 / 5.0 + 32.0),
            _ => None,
        }
    }

    fn css_px_factor(self) -> Option<f64> {
        match self {
            Self::Px => Some(1.0),
            Self::Rem | Self::Em => Some(16.0),
            Self::Pt => Some(4.0 / 3.0),
            _ => None,
        }
    }

    fn length_m_factor(self) -> Option<f64> {
        match self {
            Self::Mm => Some(0.001),
            Self::Cm => Some(0.01),
            Self::M => Some(1.0),
            Self::Km => Some(1000.0),
            Self::In => Some(0.0254),
            Self::Ft => Some(0.3048),
            Self::Yd => Some(0.9144),
            Self::Mi => Some(1609.344),
            _ => None,
        }
    }

    fn mass_g_factor(self) -> Option<f64> {
        match self {
            Self::Mg => Some(0.001),
            Self::G => Some(1.0),
            Self::Kg => Some(1000.0),
            Self::Oz => Some(28.349_523_125),
            Self::Lb => Some(453.592_37),
            _ => None,
        }
    }

    fn data_b_factor(self) -> Option<f64> {
        match self {
            Self::Byte => Some(1.0),
            Self::Kb => Some(1024.0),
            Self::Mb => Some(1024.0 * 1024.0),
            Self::Gb => Some(1024.0 * 1024.0 * 1024.0),
            Self::Tb => Some(1024.0 * 1024.0 * 1024.0 * 1024.0),
            _ => None,
        }
    }
}

fn try_eval_unit_conversion(trimmed: &str) -> Option<(String, String)> {
    let lower = trimmed.to_ascii_lowercase();
    let (lhs_raw, rhs_raw) = [" to ", " in ", " -> ", " = "]
        .iter()
        .find_map(|sep| {
            lower.find(sep).map(|idx| {
                (
                    trimmed[..idx].trim(),
                    trimmed[idx + sep.len()..].trim(),
                )
            })
        })?;
    if lhs_raw.is_empty() || rhs_raw.is_empty() {
        return None;
    }
    let to_unit = UnitKind::parse(rhs_raw)?;

    // Split lhs into numeric prefix and from_unit suffix (allowing optional space).
    let mut split_idx = 0usize;
    for (idx, ch) in lhs_raw.char_indices() {
        if (idx == 0 && (ch == '+' || ch == '-'))
            || ch.is_ascii_digit()
            || ch == '.'
            || ch == ','
        {
            split_idx = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    if split_idx == 0 || split_idx >= lhs_raw.len() {
        return None;
    }
    let num_part = lhs_raw[..split_idx].trim();
    let unit_part = lhs_raw[split_idx..].trim();
    let value = parse_simple_calc_number(num_part)?;
    let from_unit = UnitKind::parse(unit_part)?;
    let converted = UnitKind::convert(value, from_unit, to_unit)?;
    if !converted.is_finite() {
        return None;
    }
    let formatted = format!("{} {}", format_calc_number(converted, 4), to_unit.label());
    let label = format!(
        "{} {} → {}",
        format_calc_number(value, 4),
        from_unit.label(),
        to_unit.label()
    );
    Some((formatted, label))
}

fn format_calc_number(val: f64, max_decimals: usize) -> String {
    let clean = if val.abs() < 1e-12 { 0.0 } else { val };
    if clean.abs() < 1e15 && (clean - clean.round()).abs() < 1e-9 {
        return format!("{}", clean.round() as i64);
    }
    let raw = format!("{clean:.max_decimals$}");
    if raw.contains('.') {
        let trimmed = raw.trim_end_matches('0').trim_end_matches('.');
        if trimmed == "-0" {
            "0".to_string()
        } else {
            trimmed.to_string()
        }
    } else {
        raw
    }
}

/// Parses an OpenSearch JSON suggestion response (`[query, [s1, s2, ...]]`) returned by
/// DuckDuckGo (`/ac/?q=...&type=list`) and Google (`/complete/search?client=firefox&q=...`).
/// Trims entries, skips empty strings and exact query echoes, deduplicates case-insensitively,
/// and caps to `max_items`.
pub fn parse_opensearch_suggestions_json(body: &str, max_items: usize) -> Vec<String> {
    if max_items == 0 || body.trim().is_empty() {
        return Vec::new();
    }
    let Ok(val) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    let orig_query = arr
        .first()
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let Some(suggestions) = arr.get(1).and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(max_items.min(suggestions.len()));
    let mut seen = std::collections::HashSet::new();
    if !orig_query.is_empty() {
        seen.insert(orig_query);
    }
    for item in suggestions {
        if out.len() >= max_items {
            break;
        }
        let Some(raw) = item.as_str() else {
            continue;
        };
        let cleaned = raw.trim();
        if cleaned.is_empty() || cleaned.chars().any(char::is_control) {
            continue;
        }
        let key = cleaned.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(cleaned.to_string());
        }
    }
    out
}

/// Returns `true` when `raw` is a plain search string suitable for opt-in remote search
/// suggestions (`>= 2` chars, not a URL/domain/internal route, not a `!` bang, not a calculator
/// expression, and containing no credentials/tokens).
pub fn is_plain_search_suggestion_query(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.chars().count() < 2 || trimmed.len() > 200 {
        return false;
    }
    if trimmed.starts_with('!') || trimmed.contains("://") || trimmed.contains('@') {
        return false;
    }
    if is_internal_url(trimmed)
        || trimmed.eq_ignore_ascii_case("about:blank")
        || trimmed
            .get(..12)
            .is_some_and(|p| p.eq_ignore_ascii_case("view-source:"))
    {
        return false;
    }
    if evaluate_omnibox_calc(trimmed).is_some() {
        return false;
    }
    // Skip single-token inputs that look like direct URLs / hostnames (e.g. `github.com`, `localhost:8080`).
    if !trimmed.chars().any(char::is_whitespace) {
        let auth_end = trimmed.find(['/', '?', '#']).unwrap_or(trimmed.len());
        let authority = &trimmed[..auth_end];
        if resolve_authority_to_url(authority, trimmed).is_some() {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_opensearch_suggestions_json_extracts_clean_unique_items() {
        let ddg = r#"["rust",["rust lang","Rust Lang","rust book","rustup","rust playground","rust"]]"#;
        assert_eq!(
            parse_opensearch_suggestions_json(ddg, 4),
            vec!["rust lang", "rust book", "rustup", "rust playground"]
        );

        let google = r#"["anvil",["  anvil browser  ","","anvil\nctrl","anvil rust"],[],{}]"#;
        assert_eq!(
            parse_opensearch_suggestions_json(google, 4),
            vec!["anvil browser", "anvil rust"]
        );

        assert!(parse_opensearch_suggestions_json("not json", 4).is_empty());
        assert!(parse_opensearch_suggestions_json(r#"{"bad":1}"#, 4).is_empty());
        assert!(parse_opensearch_suggestions_json(ddg, 0).is_empty());
    }

    #[test]
    fn plain_search_suggestion_query_filters_urls_bangs_and_calc() {
        assert!(is_plain_search_suggestion_query("rust tokio"));
        assert!(is_plain_search_suggestion_query("istanbul"));
        assert!(!is_plain_search_suggestion_query("a"));
        assert!(!is_plain_search_suggestion_query("!yt rust"));
        assert!(!is_plain_search_suggestion_query("2 + 2"));
        assert!(!is_plain_search_suggestion_query("https://example.com"));
        assert!(!is_plain_search_suggestion_query("github.com"));
        assert!(!is_plain_search_suggestion_query("anvil://settings"));
        assert!(!is_plain_search_suggestion_query("user@example.com"));
    }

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

    #[test]
    fn strip_tracking_params_cleans_known_trackers_and_preserves_legit_params_and_fragments() {
        assert_eq!(
            strip_tracking_params("https://www.youtube.com/watch?v=abc&si=xyz"),
            "https://www.youtube.com/watch?v=abc"
        );
        assert_eq!(
            strip_tracking_params("https://www.instagram.com/p/123/?igshid=123"),
            "https://www.instagram.com/p/123/"
        );
        assert_eq!(
            strip_tracking_params(
                "https://shop.example/item?id=42&utm_source=x&UTM_MEDIUM=email&fbclid=aaa&gclid=bbb&dclid=ccc&gbraid=1&wbraid=2&msclkid=3&mc_cid=4&mc_eid=5&yclid=6&spm=7&ref_src=tw&ref_url=u&_hsenc=8&_hsmi=9&mkt_tok=10&sort=asc#reviews"
            ),
            "https://shop.example/item?id=42&sort=asc#reviews"
        );
        // No tracking params -> untouched
        assert_eq!(
            strip_tracking_params("https://example.com/search?q=rust+lang&page=2#top"),
            "https://example.com/search?q=rust+lang&page=2#top"
        );
        // Non-HTTP passthrough
        assert_eq!(strip_tracking_params("anvil://home"), "anvil://home");
        assert_eq!(strip_tracking_params("about:blank"), "about:blank");
        assert_eq!(
            strip_tracking_params("mailto:test@example.com?utm_source=x"),
            "mailto:test@example.com?utm_source=x"
        );
        assert_eq!(strip_tracking_params("not a url"), "not a url");
    }

    #[test]
    fn evaluate_omnibox_calc_handles_arithmetic_percentages_units_and_rejects_non_calc() {
        assert_eq!(evaluate_omnibox_calc("2 + 3 * 4").unwrap().0, "14");
        assert_eq!(evaluate_omnibox_calc("(2 + 3) * 4").unwrap().0, "20");
        assert_eq!(evaluate_omnibox_calc("2 ^ 3 ^ 2").unwrap().0, "512");
        assert_eq!(evaluate_omnibox_calc("10 % 3").unwrap().0, "1");
        assert_eq!(evaluate_omnibox_calc("12,5 + 3,5").unwrap().0, "16");
        assert_eq!(evaluate_omnibox_calc("-5 + 12").unwrap().0, "7");
        assert_eq!(evaluate_omnibox_calc("0.1 + 0.2").unwrap().0, "0.3");

        // Percentages
        assert_eq!(evaluate_omnibox_calc("20% of 450").unwrap().0, "90");
        assert_eq!(evaluate_omnibox_calc("450 + 20%").unwrap().0, "540");
        assert_eq!(evaluate_omnibox_calc("450 - 15%").unwrap().0, "382.5");

        // Unit conversions
        assert_eq!(evaluate_omnibox_calc("16px to rem").unwrap().0, "1 rem");
        assert_eq!(evaluate_omnibox_calc("2rem to px").unwrap().0, "32 px");
        assert_eq!(evaluate_omnibox_calc("10km to mi").unwrap().0, "6.2137 mi");
        assert_eq!(evaluate_omnibox_calc("100c to f").unwrap().0, "212 °F");
        assert_eq!(evaluate_omnibox_calc("72f to c").unwrap().0, "22.2222 °C");
        assert_eq!(evaluate_omnibox_calc("2048mb to gb").unwrap().0, "2 GB");
        assert_eq!(evaluate_omnibox_calc("1.5gb to mb").unwrap().0, "1536 MB");
        assert_eq!(evaluate_omnibox_calc("10kg to lb").unwrap().0, "22.0462 lb");
        assert_eq!(evaluate_omnibox_calc("50cm to in").unwrap().0, "19.685 in");

        // Must never trigger on bare numbers, IPs, URLs, division by zero, or deep recursion
        for non_calc in [
            "",
            "12345",
            "-42",
            "3.14",
            "127.0.0.1",
            "192.168.1.1",
            "https://example.com/1+1",
            "!g 2+2",
            "1 / 0",
            "10 % 0",
            "10 ^ 5000",
            "10kg to mb",
            "hello world",
        ] {
            assert_eq!(
                evaluate_omnibox_calc(non_calc),
                None,
                "should not evaluate {non_calc:?}"
            );
        }
        let deep = format!("{}1+1{}", "(".repeat(40), ")".repeat(40));
        assert_eq!(evaluate_omnibox_calc(&deep), None);
    }

    #[test]
    fn matching_search_bangs_lists_and_filters_supported_bangs() {
        assert!(matching_search_bangs("rust").is_empty());
        assert!(matching_search_bangs("").is_empty());

        let all = matching_search_bangs("!");
        let codes: Vec<&str> = all.iter().map(|(b, _, _)| *b).collect();
        assert_eq!(codes, vec!["!g", "!d", "!y", "!b", "!br", "!yt", "!gh", "!w"]);

        let g_matches: Vec<&str> = matching_search_bangs("!g").iter().map(|(b, _, _)| *b).collect();
        assert_eq!(g_matches, vec!["!g", "!gh"]);

        let g_exact: Vec<&str> = matching_search_bangs("!g rust")
            .iter()
            .map(|(b, _, _)| *b)
            .collect();
        assert_eq!(g_exact, vec!["!g"]);

        let b_matches: Vec<&str> = matching_search_bangs("!b").iter().map(|(b, _, _)| *b).collect();
        assert_eq!(b_matches, vec!["!b", "!br"]);

        let yt_matches: Vec<&str> = matching_search_bangs("!YT")
            .iter()
            .map(|(b, _, _)| *b)
            .collect();
        assert_eq!(yt_matches, vec!["!yt"]);

        assert!(matching_search_bangs("!unknown").is_empty());
    }
}
