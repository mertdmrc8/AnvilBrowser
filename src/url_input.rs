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
                if scheme.eq_ignore_ascii_case("file") || parsed.host_str().is_some() {
                    return parsed.into();
                }
            }
        }
        return search_with_custom(trimmed, engine, custom_search_url);
    }

    let auth_end = trimmed.find(['/', '?', '#']).unwrap_or(trimmed.len());
    let authority = &trimmed[..auth_end];
    let rest = &trimmed[auth_end..];

    // Guard against scheme-less `user:pass@host` leaking credentials to a search engine.
    if let Some((userinfo, host_part)) = authority.rsplit_once('@') {
        if userinfo.contains(':') && !host_part.is_empty() {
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
        "!ddg" => url::Url::parse_with_params("https://duckduckgo.com/", [("q", query)]),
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
}
