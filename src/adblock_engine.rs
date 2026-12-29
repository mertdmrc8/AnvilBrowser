use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use adblock::engine::Engine;
use adblock::lists::{parse_filter, FilterSet, ParseOptions};
use adblock::request::Request;
use url::Host;

use crate::config::atomic_write_bytes;
use crate::url_input::extract_domain;

const BUNDLED_RULES: &str = include_str!("../assets/filters/default_rules.txt");
const ENGINE_CACHE_FILE: &str = "engine.dat";
const MAX_CACHE_BYTES: u64 = 64 * 1024 * 1024;

const MAX_COSMETIC_SELECTORS: usize = 512;
const SELECTORS_PER_RULE: usize = 64;
const MAX_SELECTOR_LEN: usize = 512;

const FETCH_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_LIST_BYTES: u64 = 16 * 1024 * 1024;
const ONLINE_LIST_URLS: &[&str] = &[
    "https://easylist.to/easylist/easylist.txt",
    "https://easylist.to/easylist/easyprivacy.txt",
];

const PROTECTED_GOOGLE_DOMAINS: &[&str] = &[
    "accounts.google.com",
    "labs.google",
    "aisandbox-pa.googleapis.com",
    "apis.google.com",
    "googleusercontent.com",
    "gstatic.com",
    "oauth2.googleapis.com",
];

const YOUTUBE_MITIGATION_JS: &str = r##"(function () {
  "use strict";
  if (window.__anvilYtMitigationInstalled) return;
  window.__anvilYtMitigationInstalled = true;

  var STYLE_ID = "anvil-yt-ad-hide";
  var AD_CSS = [
    "ytd-ad-slot-renderer",
    "ytd-banner-promo-renderer",
    "ytd-statement-banner-renderer",
    "ytd-in-feed-ad-layout-renderer",
    "ytd-display-ad-renderer",
    "ytd-promoted-sparkles-web-renderer",
    "ytd-promoted-video-renderer",
    "ytd-action-companion-ad-renderer",
    "ytd-companion-slot-renderer",
    "ytd-player-legacy-desktop-watch-ads-renderer",
    "ytm-promoted-sparkles-web-renderer",
    "ytm-companion-ad-renderer",
    "#player-ads",
    "#masthead-ad",
    ".ytp-ad-overlay-container",
    ".ytp-ad-message-container",
    ".video-ads.ytp-ad-module"
  ].join(", ") + " { display: none !important; }";

  var SKIP_SELECTORS = [
    ".ytp-skip-ad-button",
    ".ytp-ad-skip-button",
    ".ytp-ad-skip-button-modern",
    ".ytp-ad-skip-button-slot button"
  ];

  var savedMuted = null;
  var savedRate = null;
  var scheduled = false;

  function ensureStyle() {
    var root = document.head || document.documentElement;
    if (!root || document.getElementById(STYLE_ID)) return;
    var style = document.createElement("style");
    style.id = STYLE_ID;
    style.textContent = AD_CSS;
    root.appendChild(style);
  }

  function clickSkipButton() {
    for (var i = 0; i < SKIP_SELECTORS.length; i++) {
      var btn = document.querySelector(SKIP_SELECTORS[i]);
      if (btn && btn.offsetParent !== null) {
        try { btn.click(); } catch (_) {}
      }
    }
  }

  function mitigatePlayerAd() {
    var player = document.querySelector(".html5-video-player");
    if (!player) return;
    var video = player.querySelector("video.html5-main-video") || player.querySelector("video");
    var adShowing = player.classList.contains("ad-showing");

    if (adShowing) {
      clickSkipButton();
      if (video) {
        if (savedMuted === null) savedMuted = video.muted;
        if (savedRate === null) savedRate = video.playbackRate || 1;
        try {
          video.muted = true;
          video.playbackRate = 16;
          if (Number.isFinite(video.duration) && video.duration > 0 && video.currentTime < video.duration - 0.1) {
            video.currentTime = video.duration;
          }
        } catch (_) {}
      }
    } else if (video && (savedMuted !== null || savedRate !== null)) {
      try {
        if (savedMuted !== null) video.muted = savedMuted;
        if (savedRate !== null) video.playbackRate = savedRate;
      } catch (_) {}
      savedMuted = null;
      savedRate = null;
    }
  }

  function runTick() {
    scheduled = false;
    ensureStyle();
    mitigatePlayerAd();
  }

  function scheduleTick() {
    if (scheduled) return;
    scheduled = true;
    window.setTimeout(runTick, 120);
  }

  runTick();
  window.addEventListener("yt-navigate-finish", scheduleTick, { passive: true });
  window.addEventListener("popstate", scheduleTick, { passive: true });

  var observer = new MutationObserver(scheduleTick);
  var target = document.documentElement || document;
  if (target) {
    observer.observe(target, { childList: true, subtree: true, attributes: true, attributeFilter: ["class"] });
  }
})();"##;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdblockDecision {
    pub blocked: bool,
    pub matched_rule: Option<String>,
}

impl AdblockDecision {
    fn allow() -> Self {
        Self {
            blocked: false,
            matched_rule: None,
        }
    }
}

pub struct AdblockService {
    engine: Engine,
}

impl AdblockService {
    /// Loads the serialized `filters_dir/engine.dat` snapshot if valid; otherwise compiles the
    /// bundled baseline ruleset and atomically persists a fresh snapshot to `filters_dir/engine.dat`.
    pub fn from_bundled_or_cache(filters_dir: &Path) -> Self {
        let cache_path = filters_dir.join(ENGINE_CACHE_FILE);
        if let Some(engine) = try_load_cached_engine(&cache_path) {
            return Self { engine };
        }

        let engine = build_engine(&[BUNDLED_RULES], false);
        let snapshot = engine.serialize();
        let _ = atomic_write_bytes(&cache_path, &snapshot);
        Self { engine }
    }

    /// Builds an [`AdblockService`] directly from explicit rule lines (debug metadata enabled for tests).
    pub fn from_rules_for_test(rules: &[&str]) -> Self {
        let joined = rules.join("\n");
        let engine = build_engine(&[joined.as_str()], true);
        Self { engine }
    }

    /// Returns `true` when `page_url`'s normalized host matches any entry in `paused_domains`
    /// (exact match, `.`-delimited subdomain, single leading `www.` normalization, and IDN/punycode
    /// normalization via [`url::Host::parse`]).
    pub fn is_page_paused(page_url: &str, paused_domains: &BTreeSet<String>) -> bool {
        if paused_domains.is_empty() {
            return false;
        }
        let Some(page_host) = extract_normalized_host(page_url) else {
            return false;
        };
        let normalized_page = strip_www_prefix(&page_host);

        paused_domains.iter().any(|entry| {
            let Some(pattern_host) = normalize_domain_pattern(entry) else {
                return false;
            };
            let normalized_pattern = strip_www_prefix(&pattern_host);
            host_matches_domain(normalized_page, normalized_pattern)
        })
    }

    /// Returns `true` for protected Google Auth and Google Flow endpoints and their subdomains
    /// using strict exact or `.`-delimited subdomain boundaries.
    pub fn is_protected_google_endpoint(url: &str) -> bool {
        let Some(host) = extract_normalized_host(url) else {
            return false;
        };
        PROTECTED_GOOGLE_DOMAINS
            .iter()
            .any(|&protected| host_matches_domain(&host, protected))
    }

    /// Evaluates whether a network request should be blocked, honoring global disable, per-site
    /// pause parity, and the protected Google Auth/Flow compatibility guard.
    pub fn check_request(
        &self,
        request_url: &str,
        page_url: &str,
        resource_type: &str,
        paused_domains: &BTreeSet<String>,
        enabled: bool,
    ) -> AdblockDecision {
        if !enabled
            || Self::is_page_paused(page_url, paused_domains)
            || Self::is_protected_google_endpoint(request_url)
        {
            return AdblockDecision::allow();
        }

        let Ok(request) = Request::new(request_url, page_url, resource_type, "get") else {
            return AdblockDecision::allow();
        };

        let result = self.engine.check_network_request(&request);
        if result.should_block() {
            AdblockDecision {
                blocked: true,
                matched_rule: result.filter.and_then(|info| info.raw_line),
            }
        } else {
            AdblockDecision::allow()
        }
    }

    /// Returns sanitized, chunked CSS rules to hide ad containers on `page_url`, or `None` when
    /// disabled, paused, on a protected Google page, or when no safe hide selectors apply.
    pub fn cosmetic_css_for_page(
        &self,
        page_url: &str,
        paused_domains: &BTreeSet<String>,
        enabled: bool,
    ) -> Option<String> {
        if !enabled
            || Self::is_page_paused(page_url, paused_domains)
            || Self::is_protected_google_endpoint(page_url)
        {
            return None;
        }
        extract_domain(page_url)?;

        let resources = self.engine.url_cosmetic_resources(page_url);
        let mut selectors: Vec<String> = resources
            .hide_selectors
            .into_iter()
            .filter_map(|sel| {
                let trimmed = sel.trim();
                is_safe_css_selector(trimmed).then(|| trimmed.to_string())
            })
            .collect();

        if selectors.is_empty() {
            return None;
        }

        selectors.sort();
        selectors.dedup();
        selectors.truncate(MAX_COSMETIC_SELECTORS);

        let css = selectors
            .chunks(SELECTORS_PER_RULE)
            .map(|chunk| format!("{} {{ display: none !important; }}", chunk.join(", ")))
            .collect::<Vec<_>>()
            .join("\n");

        Some(css)
    }

    /// Returns the lightweight YouTube ad-mitigation script strictly for `youtube.com` and its
    /// subdomains when adblocking is enabled and the page is not paused.
    pub fn youtube_mitigation_script(
        &self,
        page_url: &str,
        paused_domains: &BTreeSet<String>,
        enabled: bool,
    ) -> Option<&'static str> {
        if !enabled || Self::is_page_paused(page_url, paused_domains) {
            return None;
        }
        let host = extract_normalized_host(page_url)?;
        host_matches_domain(&host, "youtube.com").then_some(YOUTUBE_MITIGATION_JS)
    }

    /// Downloads EasyList and EasyPrivacy over HTTPS with timeout and size caps, combines them
    /// with the bundled baseline rules, persists `filters_dir/engine.dat` atomically, and swaps
    /// the running engine only after the entire rebuild and write succeed.
    pub fn refresh_online_lists(&mut self, filters_dir: &Path) -> Result<usize, String> {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(FETCH_TIMEOUT))
            .https_only(true)
            .build();
        let agent: ureq::Agent = config.into();

        let mut fetched = Vec::with_capacity(ONLINE_LIST_URLS.len());
        for &url in ONLINE_LIST_URLS {
            let body = agent
                .get(url)
                .call()
                .map_err(|err| format!("failed to fetch {url}: {err}"))?
                .body_mut()
                .with_config()
                .limit(MAX_LIST_BYTES)
                .read_to_string()
                .map_err(|err| format!("failed to read {url}: {err}"))?;
            validate_filter_list(&body, url)?;
            fetched.push(body);
        }

        self.rebuild_and_persist(filters_dir, &fetched)
    }

    fn rebuild_and_persist(
        &mut self,
        filters_dir: &Path,
        extra_lists: &[String],
    ) -> Result<usize, String> {
        let mut all_lists = Vec::with_capacity(1 + extra_lists.len());
        all_lists.push(BUNDLED_RULES);
        for list in extra_lists {
            validate_filter_list(list, "filter list")?;
            all_lists.push(list.as_str());
        }

        let total_rules: usize = all_lists.iter().map(|list| count_parsed_rules(list)).sum();
        let new_engine = build_engine(&all_lists, false);
        let snapshot = new_engine.serialize();
        let cache_path = filters_dir.join(ENGINE_CACHE_FILE);
        atomic_write_bytes(&cache_path, &snapshot)
            .map_err(|err| format!("failed to persist filter cache: {err}"))?;

        self.engine = new_engine;
        Ok(total_rules)
    }
}

fn try_load_cached_engine(cache_path: &Path) -> Option<Engine> {
    let meta = std::fs::metadata(cache_path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_CACHE_BYTES {
        return None;
    }
    let bytes = std::fs::read(cache_path).ok()?;
    let mut engine = Engine::default();
    engine.deserialize(&bytes).ok()?;
    Some(engine)
}

fn build_engine(lists: &[&str], debug: bool) -> Engine {
    let mut filter_set = FilterSet::new(debug);
    let options = ParseOptions::default();
    for list in lists {
        filter_set.add_filter_list((*list).to_string(), options);
    }
    Engine::new_with_filter_set(filter_set)
}

fn count_parsed_rules(list: &str) -> usize {
    let options = ParseOptions::default();
    list.lines()
        .filter(|line| parse_filter(line, false, options).is_ok())
        .count()
}

fn validate_filter_list(body: &str, source_label: &str) -> Result<(), String> {
    let trimmed = body.strip_prefix('\u{feff}').unwrap_or(body).trim_start();
    if trimmed.is_empty() {
        return Err(format!("empty filter list received from {source_label}"));
    }
    if trimmed.starts_with('<') {
        return Err(format!(
            "unexpected HTML/XML response received from {source_label}"
        ));
    }
    if count_parsed_rules(trimmed) == 0 {
        return Err(format!("no valid filter rules found in {source_label}"));
    }
    Ok(())
}

fn extract_normalized_host(url_str: &str) -> Option<String> {
    let domain = extract_domain(url_str)?;
    normalize_host(&domain)
}

fn normalize_host(raw: &str) -> Option<String> {
    let trimmed = raw.trim_matches(|c: char| c.is_whitespace() || c == '.');
    parse_normalized_host(trimmed)
}

fn normalize_domain_pattern(raw: &str) -> Option<String> {
    let trimmed = raw.trim_matches(|c: char| c.is_whitespace() || c == '.');
    let candidate = trimmed.strip_prefix("*.").unwrap_or(trimmed);
    parse_normalized_host(candidate)
}

fn parse_normalized_host(candidate: &str) -> Option<String> {
    if candidate.is_empty() || candidate.contains('*') || candidate.contains("..") {
        return None;
    }
    let host = Host::parse(candidate).ok()?;
    let normalized = host.to_string().trim_end_matches('.').to_ascii_lowercase();
    if normalized.is_empty() || normalized.contains("..") {
        None
    } else {
        Some(normalized)
    }
}

fn strip_www_prefix(host: &str) -> &str {
    match host.strip_prefix("www.") {
        Some(rest) if rest.contains('.') => rest,
        _ => host,
    }
}

fn host_matches_domain(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

fn is_safe_css_selector(selector: &str) -> bool {
    if selector.is_empty()
        || selector.len() > MAX_SELECTOR_LEN
        || selector.contains("/*")
        || selector.contains("*/")
    {
        return false;
    }

    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut paren_depth: usize = 0;
    let mut bracket_depth: usize = 0;

    for ch in selector.chars() {
        if ch.is_control() || ch == '<' || ch == '{' || ch == '}' || ch == ';' {
            return false;
        }
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '\'' | '"' => quote = Some(ch),
            '(' => paren_depth += 1,
            ')' => {
                if paren_depth == 0 {
                    return false;
                }
                paren_depth -= 1;
            }
            '[' => bracket_depth += 1,
            ']' => {
                if bracket_depth == 0 {
                    return false;
                }
                bracket_depth -= 1;
            }
            _ => {}
        }
    }

    !escaped && quote.is_none() && paren_depth == 0 && bracket_depth == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "anvil_browser_adblock_test_{label}_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn blocks_known_ad_and_tracker_requests_with_bundled_rules() {
        let dir = temp_dir("bundled_block");
        let service = AdblockService::from_bundled_or_cache(&dir);
        let paused = BTreeSet::new();

        for ad_url in [
            "https://googleads.g.doubleclick.net/pagead/id",
            "https://www.google-analytics.com/analytics.js",
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            "https://static.criteo.net/js/ld/publishertag.js",
            "https://ad.medyanet.com.tr/serve.js",
            "https://www.youtube.com/api/stats/ads?ns=yt",
        ] {
            let decision = service.check_request(
                ad_url,
                "https://news.example.com/article",
                "script",
                &paused,
                true,
            );
            assert!(decision.blocked, "expected {ad_url} to be blocked");
        }

        let normal = service.check_request(
            "https://news.example.com/assets/app.js",
            "https://news.example.com/article",
            "script",
            &paused,
            true,
        );
        assert!(!normal.blocked);

        let disabled = service.check_request(
            "https://googleads.g.doubleclick.net/pagead/id",
            "https://news.example.com/article",
            "script",
            &paused,
            false,
        );
        assert!(!disabled.blocked);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn protected_google_endpoints_are_never_blocked_and_spoofs_are_rejected() {
        let service = AdblockService::from_rules_for_test(&[
            "||googleapis.com^",
            "||google.com^",
            "||labs.google^",
            "||googleusercontent.com^",
            "||gstatic.com^",
            "||evil-labs.google^",
            "||notaccounts.google.com^",
        ]);
        let paused = BTreeSet::new();

        for safe_url in [
            "https://accounts.google.com/o/oauth2/v2/auth",
            "https://sub.accounts.google.com/check",
            "https://labs.google/fx/tools/flow",
            "https://fx.labs.google/api/generate",
            "https://aisandbox-pa.googleapis.com/v1:runVideoFx",
            "https://apis.google.com/js/api.js",
            "https://lh3.googleusercontent.com/a/avatar",
            "https://fonts.gstatic.com/s/inter/v18/font.woff2",
            "https://oauth2.googleapis.com/token",
            "https://ACCOUNTS.GOOGLE.COM:443/ServiceLogin",
            "https://labs.google./fx",
        ] {
            assert!(
                AdblockService::is_protected_google_endpoint(safe_url),
                "expected {safe_url} to be protected"
            );
            let decision = service.check_request(
                safe_url,
                "https://example.com/",
                "xmlhttprequest",
                &paused,
                true,
            );
            assert!(
                !decision.blocked,
                "protected Google endpoint {safe_url} was blocked"
            );
        }

        for spoof_url in [
            "https://evil-labs.google/payload.js",
            "https://notaccounts.google.com/phish",
            "https://labs.google.evil.com/x",
            "https://evilgoogleusercontent.com/x",
            "https://gstatic.com.evil.org/x",
            "about:blank",
            "javascript:alert(1)",
        ] {
            assert!(
                !AdblockService::is_protected_google_endpoint(spoof_url),
                "expected {spoof_url} NOT to be protected"
            );
        }

        let spoof_decision = service.check_request(
            "https://evil-labs.google/payload.js",
            "https://example.com/",
            "script",
            &paused,
            true,
        );
        assert!(spoof_decision.blocked);
        assert_eq!(
            spoof_decision.matched_rule.as_deref(),
            Some("||evil-labs.google^")
        );
    }

    #[test]
    fn page_pause_handles_www_subdomains_idn_and_blocks_spoofs() {
        let mut paused = BTreeSet::new();
        paused.insert("youtube.com".to_string());
        paused.insert("www.example.org".to_string());
        paused.insert("xn--mnich-kva.example".to_string());
        paused.insert("   ".to_string());
        paused.insert("...".to_string());

        assert!(AdblockService::is_page_paused(
            "https://youtube.com/watch?v=1",
            &paused
        ));
        assert!(AdblockService::is_page_paused(
            "https://www.youtube.com/watch?v=1",
            &paused
        ));
        assert!(AdblockService::is_page_paused(
            "https://m.youtube.com/watch?v=1",
            &paused
        ));
        assert!(AdblockService::is_page_paused(
            "https://www.example.org/news",
            &paused
        ));
        assert!(AdblockService::is_page_paused(
            "https://example.org/news",
            &paused
        ));
        assert!(AdblockService::is_page_paused(
            "https://m\u{00fc}nich.example/page",
            &paused
        ));
        assert!(AdblockService::is_page_paused(
            "https://sub.m\u{00fc}nich.example/page",
            &paused
        ));

        assert!(!AdblockService::is_page_paused(
            "https://evil-youtube.com/watch?v=1",
            &paused
        ));
        assert!(!AdblockService::is_page_paused(
            "https://youtube.com.evil.com/",
            &paused
        ));
        assert!(!AdblockService::is_page_paused(
            "https://vimeo.com/123",
            &paused
        ));
        assert!(!AdblockService::is_page_paused("about:blank", &paused));

        // Verify network blocking respects pause too.
        let service = AdblockService::from_rules_for_test(&["||doubleclick.net^"]);
        assert!(
            !service
                .check_request(
                    "https://googleads.g.doubleclick.net/ad.js",
                    "https://www.youtube.com/watch?v=1",
                    "script",
                    &paused,
                    true,
                )
                .blocked
        );
        assert!(
            service
                .check_request(
                    "https://googleads.g.doubleclick.net/ad.js",
                    "https://evil-youtube.com/watch?v=1",
                    "script",
                    &paused,
                    true,
                )
                .blocked
        );
    }

    #[test]
    fn cosmetic_css_hides_ad_slots_and_respects_pause_disable_and_google_guard() {
        let service = AdblockService::from_rules_for_test(&[
            "news.example.com##.ad-banner-slot",
            "news.example.com###top-ad",
            "accounts.google.com##.login-form",
            "labs.google##.flow-toolbar",
        ]);
        let empty = BTreeSet::new();

        let css = service
            .cosmetic_css_for_page("https://news.example.com/story", &empty, true)
            .expect("expected cosmetic CSS for news.example.com");
        assert!(css.contains(".ad-banner-slot"), "got CSS: {css}");
        assert!(css.contains("#top-ad"), "got CSS: {css}");
        assert!(css.contains("display: none !important"), "got CSS: {css}");

        assert_eq!(
            service.cosmetic_css_for_page("https://news.example.com/story", &empty, false),
            None
        );

        let mut paused = BTreeSet::new();
        paused.insert("example.com".to_string());
        assert_eq!(
            service.cosmetic_css_for_page("https://news.example.com/story", &paused, true),
            None
        );

        assert_eq!(
            service.cosmetic_css_for_page("https://accounts.google.com/signin", &empty, true),
            None
        );
        assert_eq!(
            service.cosmetic_css_for_page("https://labs.google/fx/tools/flow", &empty, true),
            None
        );
        assert_eq!(
            service.cosmetic_css_for_page("https://clean.example.net/", &empty, true),
            None
        );
    }

    #[test]
    fn cosmetic_css_sanitizes_unsafe_selectors_and_caps_huge_lists() {
        let mut rules = vec![
            "test.example##.valid-ad".to_string(),
            "test.example##.bad</style><script>alert(1)</script>".to_string(),
            "test.example##.bad{color:red}".to_string(),
            "test.example##.bad;position:fixed".to_string(),
            "test.example##.unclosed[attr='x".to_string(),
            "test.example##.comment/*hidden*/".to_string(),
        ];
        for i in 0..700 {
            rules.push(format!("huge.example##.ad-slot-{i:04}"));
        }
        let refs: Vec<&str> = rules.iter().map(String::as_str).collect();
        let service = AdblockService::from_rules_for_test(&refs);
        let empty = BTreeSet::new();

        let safe_css = service
            .cosmetic_css_for_page("https://test.example/", &empty, true)
            .expect("expected valid selector to survive");
        assert!(safe_css.contains(".valid-ad"));
        assert!(!safe_css.to_ascii_lowercase().contains("</style"));
        assert!(!safe_css.contains("<script"));
        assert!(!safe_css.contains("color:red"));
        assert!(!safe_css.contains("position:fixed"));
        assert!(!safe_css.contains("unclosed"));
        assert!(!safe_css.contains("/*"));

        let huge_css = service
            .cosmetic_css_for_page("https://huge.example/", &empty, true)
            .expect("expected capped CSS");
        let selector_count = huge_css.matches(".ad-slot-").count();
        assert!(
            selector_count > 0 && selector_count <= MAX_COSMETIC_SELECTORS,
            "expected capped selectors <= {MAX_COSMETIC_SELECTORS}, got {selector_count}"
        );
        assert!(
            huge_css.lines().count() > 1,
            "expected chunked CSS rules across multiple lines"
        );
    }

    #[test]
    fn youtube_mitigation_script_scoped_strictly_and_respects_pause() {
        let service = AdblockService::from_rules_for_test(&[]);
        let empty = BTreeSet::new();

        for yt_url in [
            "https://www.youtube.com/watch?v=abc",
            "https://youtube.com/",
            "https://m.youtube.com/watch?v=abc",
        ] {
            let script = service.youtube_mitigation_script(yt_url, &empty, true);
            assert!(script.is_some(), "expected script for {yt_url}");
            assert!(!script.unwrap().trim().is_empty());
            assert_eq!(
                service.youtube_mitigation_script(yt_url, &empty, false),
                None
            );
        }

        for other_url in [
            "https://evil-youtube.com/watch?v=abc",
            "https://youtube.com.evil.com/",
            "https://vimeo.com/123",
            "https://accounts.google.com/",
            "https://labs.google/fx/tools/flow",
        ] {
            assert_eq!(
                service.youtube_mitigation_script(other_url, &empty, true),
                None,
                "unexpected script for {other_url}"
            );
        }

        let mut paused_root = BTreeSet::new();
        paused_root.insert("youtube.com".to_string());
        assert_eq!(
            service.youtube_mitigation_script(
                "https://www.youtube.com/watch?v=1",
                &paused_root,
                true
            ),
            None
        );

        let mut paused_www = BTreeSet::new();
        paused_www.insert("www.youtube.com".to_string());
        assert_eq!(
            service.youtube_mitigation_script(
                "https://www.youtube.com/watch?v=1",
                &paused_www,
                true
            ),
            None
        );
    }

    #[test]
    fn snapshot_cache_persists_reloads_and_recovers_from_corrupt_file() {
        let dir = temp_dir("snapshot_cache");
        let cache_file = dir.join("engine.dat");
        assert!(!cache_file.exists());

        let first = AdblockService::from_bundled_or_cache(&dir);
        assert!(cache_file.is_file(), "expected engine.dat to be created");
        let valid_len = std::fs::metadata(&cache_file).unwrap().len();
        assert!(valid_len > 0);

        let paused = BTreeSet::new();
        assert!(
            first
                .check_request(
                    "https://googleads.g.doubleclick.net/pagead/id",
                    "https://news.example.com/",
                    "script",
                    &paused,
                    true,
                )
                .blocked
        );

        // Reload from valid cache snapshot.
        let reloaded = AdblockService::from_bundled_or_cache(&dir);
        assert!(
            reloaded
                .check_request(
                    "https://googleads.g.doubleclick.net/pagead/id",
                    "https://news.example.com/",
                    "script",
                    &paused,
                    true,
                )
                .blocked
        );

        // Corrupt engine.dat and confirm graceful recovery without panicking.
        std::fs::write(&cache_file, b"CORRUPT_TRUNCATED_ENGINE_DAT").unwrap();
        let recovered = AdblockService::from_bundled_or_cache(&dir);
        assert!(
            recovered
                .check_request(
                    "https://googleads.g.doubleclick.net/pagead/id",
                    "https://news.example.com/",
                    "script",
                    &paused,
                    true,
                )
                .blocked
        );
        // Corrupt file should have been replaced with a valid snapshot again.
        assert_ne!(
            std::fs::read(&cache_file).unwrap(),
            b"CORRUPT_TRUNCATED_ENGINE_DAT"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bundled_rules_match_youtube_cosmetic_and_preserve_google_auth() {
        let dir = temp_dir("bundled_cosmetic");
        let service = AdblockService::from_bundled_or_cache(&dir);
        let paused = BTreeSet::new();

        let yt_css = service
            .cosmetic_css_for_page("https://www.youtube.com/watch?v=1", &paused, true)
            .expect("expected YouTube cosmetic rules from bundled baseline");
        assert!(yt_css.contains("ytd-ad-slot-renderer"), "got: {yt_css}");

        assert_eq!(
            service.cosmetic_css_for_page("https://accounts.google.com/", &paused, true),
            None
        );
        assert_eq!(
            service.cosmetic_css_for_page("https://labs.google/fx/tools/flow", &paused, true),
            None
        );

        // Video playback & thumbnails on YouTube must remain allowed.
        assert!(
            !service
                .check_request(
                    "https://rr1---sn-example.googlevideo.com/videoplayback",
                    "https://www.youtube.com/watch?v=1",
                    "media",
                    &paused,
                    true,
                )
                .blocked
        );
        assert!(
            !service
                .check_request(
                    "https://i.ytimg.com/vi/abc/hqdefault.jpg",
                    "https://www.youtube.com/",
                    "image",
                    &paused,
                    true,
                )
                .blocked
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rebuild_validates_lists_persists_snapshot_and_keeps_running_engine_on_failure() {
        let dir = temp_dir("rebuild");
        let mut service = AdblockService::from_bundled_or_cache(&dir);
        let paused = BTreeSet::new();

        let non_comment_lines = BUNDLED_RULES
            .lines()
            .filter(|line| {
                let t = line.trim();
                !t.is_empty() && !t.starts_with('!')
            })
            .count();
        let base_count = count_parsed_rules(BUNDLED_RULES);
        assert_eq!(
            base_count, non_comment_lines,
            "expected every non-comment rule in default_rules.txt to parse cleanly"
        );
        assert!(base_count >= 150, "expected solid baseline ruleset, got {base_count}");

        // Reject HTML error page without replacing running engine.
        let html_err = service.rebuild_and_persist(&dir, &["<!DOCTYPE html><html>err</html>".to_string()]);
        assert!(html_err.is_err());
        assert!(
            service
                .check_request(
                    "https://googleads.g.doubleclick.net/pagead/id",
                    "https://news.example.com/",
                    "script",
                    &paused,
                    true,
                )
                .blocked
        );

        // Valid extra list adds rule, persists engine.dat, and survives reload.
        let total = service
            .rebuild_and_persist(&dir, &["||custom-tracker.example^".to_string()])
            .expect("expected rebuild to succeed");
        assert_eq!(total, base_count + 1);
        assert!(
            service
                .check_request(
                    "https://custom-tracker.example/beacon.js",
                    "https://news.example.com/",
                    "script",
                    &paused,
                    true,
                )
                .blocked
        );

        let reloaded = AdblockService::from_bundled_or_cache(&dir);
        assert!(
            reloaded
                .check_request(
                    "https://custom-tracker.example/beacon.js",
                    "https://news.example.com/",
                    "script",
                    &paused,
                    true,
                )
                .blocked
        );

        // Failing atomic write (destination dir blocked by file) leaves running engine intact.
        let blocker_file = dir.join("not_a_dir");
        std::fs::write(&blocker_file, b"file").unwrap();
        let write_err =
            service.rebuild_and_persist(&blocker_file, &["||should-not-activate.example^".to_string()]);
        assert!(write_err.is_err());
        assert!(
            !service
                .check_request(
                    "https://should-not-activate.example/x.js",
                    "https://news.example.com/",
                    "script",
                    &paused,
                    true,
                )
                .blocked
        );
        assert!(
            service
                .check_request(
                    "https://custom-tracker.example/beacon.js",
                    "https://news.example.com/",
                    "script",
                    &paused,
                    true,
                )
                .blocked
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
