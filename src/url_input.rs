use std::net::Ipv4Addr;

use url::Url;

use crate::config::{SearchEngine, HOME_PAGE_URL};

pub fn resolve_omnibox(raw: &str, engine: SearchEngine) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("about:blank") {
        return "about:blank".to_string();
    }
    if trimmed.eq_ignore_ascii_case(HOME_PAGE_URL) {
        return HOME_PAGE_URL.to_string();
    }

    if trimmed.chars().any(char::is_whitespace) {
        return engine.search_url(trimmed);
    }

    if let Some(pos) = trimmed
        .find("://")
        .filter(|&p| !trimmed[..p].contains(['/', '?', '#']))
    {
        let scheme = &trimmed[..pos];
        if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") {
            if let Ok(parsed) = Url::parse(trimmed) {
                if parsed.host_str().is_some() {
                    return parsed.into();
                }
            }
        }
        return engine.search_url(trimmed);
    }

    let auth_end = trimmed.find(['/', '?', '#']).unwrap_or(trimmed.len());
    let authority = &trimmed[..auth_end];

    if let Some(scheme_prefixed) = resolve_authority_to_url(authority, trimmed) {
        if let Ok(parsed) = Url::parse(&scheme_prefixed) {
            if parsed.host_str().is_some() {
                return parsed.into();
            }
        }
    }

    engine.search_url(trimmed)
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

    let host = if let Some((h, port_str)) = authority.split_once(':') {
        if !is_valid_port(port_str) {
            return None;
        }
        h
    } else {
        authority
    };

    if host.eq_ignore_ascii_case("localhost") || host.parse::<Ipv4Addr>().is_ok() {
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

    #[test]
    fn routes_unsafe_schemes_to_search_instead_of_executing() {
        for payload in [
            "javascript:alert(1)",
            "JAVASCRIPT:alert(document.cookie)",
            "vbscript:msgbox(1)",
            "data:text/html,<script>alert(1)</script>",
            "blob:https://example.com/123",
            "file:///C:/Windows/System32",
        ] {
            let resolved = resolve_omnibox(payload, SearchEngine::Google);
            assert!(
                resolved.starts_with("https://www.google.com/search?q="),
                "payload {payload:?} resolved unexpectedly to {resolved:?}"
            );
        }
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
