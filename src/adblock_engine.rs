use std::borrow::Cow;
use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use adblock::engine::Engine;
use adblock::lists::{parse_filter, FilterSet, ParseOptions};
use adblock::request::Request;
use adblock::resources::{MimeType, PermissionMask, Resource, ResourceType};
use url::{Host, Url};

use crate::config::atomic_write_bytes;
use crate::url_input::extract_domain;

const BUNDLED_RULES: &str = include_str!("../assets/filters/default_rules.txt");
const ENGINE_CACHE_FILE: &str = "engine.dat";
const MAX_CACHE_BYTES: u64 = 64 * 1024 * 1024;
const CACHE_MAGIC: &[u8; 8] = b"ANVLADB\0";
const CACHE_SCHEMA_VERSION: u32 = 2;
const CACHE_FLAG_ONLINE: u32 = 1;
const CACHE_HEADER_LEN: usize = 8 + 4 + 4 + 8 + 4;

const MAX_COSMETIC_SELECTORS: usize = 4096;
const MAX_EARLY_GENERIC_SELECTORS: usize = 512;
const MAX_SELECTOR_LEN: usize = 512;
const GENERIC_BASELINE_URL: &str = "https://anvil-generic-baseline.invalid/";
const AUTO_REFRESH_INTERVAL_SECS: u64 = 7 * 86_400;

const FETCH_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_LIST_BYTES: u64 = 16 * 1024 * 1024;
const MIN_ONLINE_LIST_RULES: usize = 100;
const CORE_ONLINE_LIST_URLS: &[&str] = &[
    "https://easylist.to/easylist/easylist.txt",
    "https://easylist.to/easylist/easyprivacy.txt",
];
const OPTIONAL_REGIONAL_LIST_URLS: &[&str] = &[
    "https://easylist-downloads.adblockplus.org/easylistturkey.txt",
];

const PROTECTED_GOOGLE_DOMAINS: &[&str] = &[
    "accounts.google.com",
    "accounts.youtube.com",
    "consent.youtube.com",
    "consent.google.com",
    "myaccount.google.com",
    "labs.google",
    "aisandbox-pa.googleapis.com",
    "apis.google.com",
    "googleusercontent.com",
    "gstatic.com",
    "oauth2.googleapis.com",
];

const YOUTUBE_VIDEO_HOSTS: &[&str] = &[
    "youtube.com",
    "www.youtube.com",
    "m.youtube.com",
    "music.youtube.com",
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
    ".ytp-ad-image-overlay"
  ].join(", ") + " { display: none !important; }";

  var SKIP_SELECTORS = [
    ".ytp-skip-ad-button",
    ".ytp-ad-skip-button",
    ".ytp-ad-skip-button-modern",
    ".ytp-ad-skip-button-slot button"
  ];

  var savedVideo = null;
  var savedMuted = null;
  var savedRate = null;
  var appliedMuted = null;
  var appliedRate = null;
  var muteManaged = false;
  var rateManaged = false;
  var scheduled = false;

  var observer = new MutationObserver(scheduleTick);
  var observedTarget = null;

  function resetSavedState() {
    savedVideo = null;
    savedMuted = null;
    savedRate = null;
    appliedMuted = null;
    appliedRate = null;
    muteManaged = false;
    rateManaged = false;
  }

  function ensureStyle() {
    var root = document.head || document.documentElement;
    if (!root || document.getElementById(STYLE_ID)) return;
    var style = document.createElement("style");
    style.id = STYLE_ID;
    style.textContent = AD_CSS;
    root.appendChild(style);
  }

  function getPlayer() {
    return document.getElementById("movie_player") || document.querySelector(".html5-video-player");
  }

  function ensureObserver() {
    var desired = getPlayer() || document.documentElement || document;
    if (!desired || desired === observedTarget) return;
    observer.disconnect();
    observedTarget = desired;
    observer.observe(desired, {
      childList: true,
      subtree: true,
      attributes: true,
      attributeFilter: ["class"]
    });
  }

  function clickSkipButton() {
    for (var i = 0; i < SKIP_SELECTORS.length; i++) {
      var btn = document.querySelector(SKIP_SELECTORS[i]);
      if (btn && !btn.disabled && btn.getAttribute("aria-hidden") !== "true") {
        try { btn.click(); } catch (_) {}
      }
    }
  }

  function mitigatePlayerAd() {
    var player = getPlayer();
    if (!player) {
      resetSavedState();
      return;
    }

    var video = player.querySelector("video.html5-main-video") || player.querySelector("video");
    if (!video || (savedVideo !== null && video !== savedVideo)) {
      resetSavedState();
    }

    var isLive = player.classList.contains("ytp-live");
    var adShowing = player.classList.contains("ad-showing") || player.classList.contains("ad-interrupting");

    if (adShowing) {
      clickSkipButton();
      if (!video || video.ended || isLive) return;

      if (savedVideo === null) {
        savedVideo = video;
        savedMuted = video.muted;
        savedRate = video.playbackRate || 1;
        muteManaged = !video.muted;
        rateManaged = video.playbackRate !== 16;
        try {
          if (muteManaged) {
            video.muted = true;
            appliedMuted = true;
          }
          if (rateManaged) {
            video.playbackRate = 16;
            appliedRate = 16;
          }
        } catch (_) {}
      } else {
        if (muteManaged && video.muted !== appliedMuted) {
          muteManaged = false;
          savedMuted = null;
          appliedMuted = null;
        }
        if (rateManaged && video.playbackRate !== appliedRate) {
          rateManaged = false;
          savedRate = null;
          appliedRate = null;
        }
      }
    } else if (video && savedVideo === video) {
      try {
        if (muteManaged && video.muted === appliedMuted && savedMuted !== null) {
          video.muted = savedMuted;
        }
        if (rateManaged && video.playbackRate === appliedRate && savedRate !== null) {
          video.playbackRate = savedRate;
        }
      } catch (_) {}
      resetSavedState();
    }
  }

  function runTick() {
    scheduled = false;
    ensureStyle();
    ensureObserver();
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
})();"##;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdblockRedirect {
    pub content_type: String,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdblockDecision {
    pub blocked: bool,
    pub matched_rule: Option<String>,
    pub redirect: Option<AdblockRedirect>,
}

impl AdblockDecision {
    fn allow() -> Self {
        Self {
            blocked: false,
            matched_rule: None,
            redirect: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageCosmeticPlan {
    pub css: Option<String>,
    pub remove_early_css: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdblockRefreshOutcome {
    pub rule_count: usize,
    pub warning: Option<String>,
}

pub struct AdblockService {
    engine: Arc<Engine>,
    generic_selectors: Arc<HashSet<String>>,
    custom_engine: Option<Engine>,
    custom_allow_engine: Option<Engine>,
    custom_allow_domains: Vec<String>,
    custom_generic_selectors: HashSet<String>,
    cache_bundled_hash_stale: bool,
}

impl AdblockService {
    /// Creates an empty service without deserializing `engine.dat` — ideal as a staging
    /// instance before `refresh_online_lists`.
    pub fn new_empty() -> Self {
        let mut engine = Engine::default();
        attach_default_redirect_resources(&mut engine);
        Self {
            engine: Arc::new(engine),
            generic_selectors: Arc::new(HashSet::new()),
            custom_engine: None,
            custom_allow_engine: None,
            custom_allow_domains: Vec::new(),
            custom_generic_selectors: HashSet::new(),
            cache_bundled_hash_stale: false,
        }
    }

    /// Clones the shared base filter engine (`Arc::clone` in O(1)) and compiles new custom rules
    /// completely off-lock so readers in `WebResourceRequested` never stall while rules update.
    pub fn with_custom_rules(&self, custom_rules: &[String]) -> Self {
        let mut next = Self {
            engine: Arc::clone(&self.engine),
            generic_selectors: Arc::clone(&self.generic_selectors),
            custom_engine: None,
            custom_allow_engine: None,
            custom_allow_domains: Vec::new(),
            custom_generic_selectors: HashSet::new(),
            cache_bundled_hash_stale: self.cache_bundled_hash_stale,
        };
        next.apply_custom_rules(custom_rules);
        next
    }

    /// Returns `true` when the loaded online cache was built against an older bundled ruleset
    /// hash, signaling that a background refresh should run immediately to pick up hotfixes.
    pub fn needs_refresh(&self) -> bool {
        self.cache_bundled_hash_stale
    }

    /// Returns domains allowlisted via custom `@@` rules so document-start scripts skip them.
    pub fn custom_allowlisted_domains(&self) -> &[String] {
        &self.custom_allow_domains
    }

    /// Returns `true` when online filter lists should be refreshed (never updated or >= 7 days elapsed).
    pub fn should_auto_refresh(last_updated_secs: u64, now_secs: u64) -> bool {
        last_updated_secs == 0
            || now_secs.saturating_sub(last_updated_secs) >= AUTO_REFRESH_INTERVAL_SECS
    }

    /// Loads the serialized `filters_dir/engine.dat` snapshot (preserving downloaded online caches
    /// across minor app updates while marking `cache_bundled_hash_stale` if bundled rules changed);
    /// otherwise compiles the bundled baseline ruleset and atomically persists a fresh snapshot.
    pub fn from_bundled_or_cache(filters_dir: &Path) -> Self {
        let cache_path = filters_dir.join(ENGINE_CACHE_FILE);
        if let Some((mut engine, generic_selectors, stale_bundled_hash)) =
            try_load_cached_engine(&cache_path)
        {
            attach_default_redirect_resources(&mut engine);
            return Self {
                engine: Arc::new(engine),
                generic_selectors: Arc::new(generic_selectors),
                custom_engine: None,
                custom_allow_engine: None,
                custom_allow_domains: Vec::new(),
                custom_generic_selectors: HashSet::new(),
                cache_bundled_hash_stale: stale_bundled_hash,
            };
        }

        let engine = build_engine(&[BUNDLED_RULES], false);
        let generic_selectors = compute_generic_selectors(&engine);
        let encoded = encode_cache(&engine.serialize(), &generic_selectors, 0);
        let _ = atomic_write_bytes(&cache_path, &encoded);
        Self {
            engine: Arc::new(engine),
            generic_selectors: Arc::new(generic_selectors),
            custom_engine: None,
            custom_allow_engine: None,
            custom_allow_domains: Vec::new(),
            custom_generic_selectors: HashSet::new(),
            cache_bundled_hash_stale: false,
        }
    }

    /// Loads the cached or bundled engine and overlays user-defined Adblock Plus filter rules.
    pub fn from_cache_with_custom_rules(filters_dir: &Path, custom_rules: &[String]) -> Self {
        let mut service = Self::from_bundled_or_cache(filters_dir);
        service.apply_custom_rules(custom_rules);
        service
    }

    /// Compiles and applies user-defined Adblock Plus filter rules over the active engine.
    pub fn apply_custom_rules(&mut self, custom_rules: &[String]) {
        let mut block_and_cosmetic = Vec::new();
        let mut allow_rules = Vec::new();
        let mut allow_domains = Vec::new();
        for rule in custom_rules.iter().map(|s| s.trim()) {
            if rule.is_empty() || rule.starts_with('!') {
                continue;
            }
            if let Some(stripped) = rule.strip_prefix("@@") {
                let s = stripped.trim();
                if !s.is_empty() {
                    allow_rules.push(s);
                    if let Some(dom) = extract_allowlist_domain_from_rule(s) {
                        allow_domains.push(dom);
                    }
                }
            } else {
                block_and_cosmetic.push(rule);
            }
        }
        allow_domains.sort();
        allow_domains.dedup();
        self.custom_allow_domains = allow_domains;

        if block_and_cosmetic.is_empty() {
            self.custom_engine = None;
            self.custom_generic_selectors.clear();
        } else {
            let text = block_and_cosmetic.join("\n");
            let engine = build_engine(&[text.as_str()], false);
            let generic = compute_generic_selectors(&engine);
            self.custom_engine = Some(engine);
            self.custom_generic_selectors = generic;
        }

        if allow_rules.is_empty() {
            self.custom_allow_engine = None;
        } else {
            let allow_text = allow_rules.join("\n");
            self.custom_allow_engine = Some(build_engine(&[allow_text.as_str()], false));
        }
    }

    /// Builds an [`AdblockService`] directly from explicit rule lines (debug metadata enabled for tests).
    pub fn from_rules_for_test(rules: &[&str]) -> Self {
        let joined = rules.join("\n");
        let engine = build_engine(&[joined.as_str()], true);
        let generic_selectors = compute_generic_selectors(&engine);
        Self {
            engine: Arc::new(engine),
            generic_selectors: Arc::new(generic_selectors),
            custom_engine: None,
            custom_allow_engine: None,
            custom_allow_domains: Vec::new(),
            custom_generic_selectors: HashSet::new(),
            cache_bundled_hash_stale: false,
        }
    }

    /// Returns `true` when `page_url`'s normalized host matches any entry in `paused_domains`
    /// (exact match, `.`-delimited subdomain, single leading `www.` normalization, and IDN/punycode
    /// normalization via [`url::Host::parse`]).
    pub fn is_page_paused(page_url: &str, paused_domains: &BTreeSet<String>) -> bool {
        if paused_domains.is_empty() {
            return false;
        }
        let Some(page_host) = extract_http_host_cow(page_url) else {
            return false;
        };
        let normalized_page = strip_www_prefix_ascii_ci(&page_host);

        paused_domains.iter().any(|entry| {
            let Some(pattern_host) = normalize_domain_pattern_cow(entry) else {
                return false;
            };
            let normalized_pattern = strip_www_prefix_ascii_ci(&pattern_host);
            host_matches_domain_ascii_ci(normalized_page, normalized_pattern)
        })
    }

    /// Returns `true` for protected Google Auth and Google Flow endpoints and their subdomains
    /// (`http`, `https`, `ws`, and `wss`) using strict exact or `.`-delimited subdomain boundaries.
    pub fn is_protected_google_endpoint(url: &str) -> bool {
        let Some(host) = extract_request_host_cow(url) else {
            return false;
        };
        PROTECTED_GOOGLE_DOMAINS
            .iter()
            .any(|&protected| host_matches_domain_ascii_ci(&host, protected))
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
            || Self::is_protected_google_endpoint(page_url)
        {
            return AdblockDecision::allow();
        }

        let normalized_type = normalize_resource_type(resource_type);
        let Ok(request) = Request::new(request_url, page_url, &normalized_type, "get") else {
            return AdblockDecision::allow();
        };

        if let Some(ref custom_allow) = self.custom_allow_engine {
            if custom_allow.check_network_request(&request).should_block() {
                return AdblockDecision::allow();
            }
        }

        if let Some(ref custom) = self.custom_engine {
            let custom_result = custom.check_network_request(&request);
            if custom_result.should_block() {
                return AdblockDecision {
                    blocked: true,
                    matched_rule: custom_result.filter.and_then(|info| info.raw_line),
                    redirect: custom_result
                        .redirect
                        .as_deref()
                        .and_then(parse_data_uri_redirect),
                };
            }
        }

        let result = self.engine.check_network_request(&request);
        if result.should_block() {
            AdblockDecision {
                blocked: true,
                matched_rule: result.filter.and_then(|info| info.raw_line),
                redirect: result
                    .redirect
                    .as_deref()
                    .and_then(parse_data_uri_redirect),
            }
        } else {
            AdblockDecision::allow()
        }
    }

    /// Computes cosmetic CSS and whether `#__anvil_cosmetic_early` must be removed (e.g. when
    /// `$generichide`, `$elemhide`, `@@` allow rules, or page pause apply).
    pub fn cosmetic_plan_for_page(
        &self,
        page_url: &str,
        paused_domains: &BTreeSet<String>,
        enabled: bool,
    ) -> PageCosmeticPlan {
        if !enabled
            || Self::is_page_paused(page_url, paused_domains)
            || Self::is_protected_google_endpoint(page_url)
        {
            return PageCosmeticPlan {
                css: None,
                remove_early_css: true,
            };
        }
        if extract_domain(page_url).is_none() {
            return PageCosmeticPlan {
                css: None,
                remove_early_css: true,
            };
        }

        if let Some(ref custom_allow) = self.custom_allow_engine {
            if let Ok(req) = Request::new(page_url, page_url, "document", "get") {
                if custom_allow.check_network_request(&req).should_block() {
                    return PageCosmeticPlan {
                        css: None,
                        remove_early_css: true,
                    };
                }
            }
        }

        let mut site_specific = Vec::new();
        let mut generic = Vec::new();
        let mut exceptions: HashSet<String> = HashSet::new();

        let resources = self.engine.url_cosmetic_resources(page_url);
        let mut generichide = resources.generichide;
        for ex in resources.exceptions {
            let trimmed = ex.trim();
            if !trimmed.is_empty() {
                exceptions.insert(trimmed.to_string());
            }
        }
        for sel in resources.hide_selectors {
            let trimmed = sel.trim();
            if !is_safe_css_selector(trimmed) {
                continue;
            }
            if self.generic_selectors.contains(trimmed) {
                if !generichide {
                    generic.push(trimmed.to_string());
                }
            } else {
                site_specific.push(trimmed.to_string());
            }
        }

        if let Some(ref custom) = self.custom_engine {
            let custom_resources = custom.url_cosmetic_resources(page_url);
            if custom_resources.generichide {
                generichide = true;
            }
            for ex in custom_resources.exceptions {
                let trimmed = ex.trim();
                if !trimmed.is_empty() {
                    exceptions.insert(trimmed.to_string());
                }
            }
            for sel in custom_resources.hide_selectors {
                let trimmed = sel.trim();
                if !is_safe_css_selector(trimmed) {
                    continue;
                }
                if self.custom_generic_selectors.contains(trimmed) {
                    if !generichide {
                        generic.push(trimmed.to_string());
                    }
                } else {
                    site_specific.push(trimmed.to_string());
                }
            }
        }

        if generichide {
            generic.clear();
        }
        if !exceptions.is_empty() {
            site_specific.retain(|sel| !exceptions.contains(sel));
            generic.retain(|sel| !exceptions.contains(sel));
        }

        if site_specific.is_empty() && generic.is_empty() {
            return PageCosmeticPlan {
                css: None,
                remove_early_css: true,
            };
        }

        site_specific.sort();
        site_specific.dedup();
        generic.sort();
        generic.dedup();

        let mut selected = site_specific;
        if selected.len() > MAX_COSMETIC_SELECTORS {
            selected.truncate(MAX_COSMETIC_SELECTORS);
        } else {
            let remaining = MAX_COSMETIC_SELECTORS - selected.len();
            selected.extend(generic.into_iter().take(remaining));
        }

        let css = selected
            .iter()
            .map(|sel| format!("{sel} {{ display: none !important; }}"))
            .collect::<Vec<_>>()
            .join("\n");

        PageCosmeticPlan {
            css: Some(css),
            remove_early_css: generichide || !exceptions.is_empty(),
        }
    }

    /// Returns sanitized, fault-isolated CSS rules (one rule per selector) to hide ad containers on
    /// `page_url`, prioritizing site-specific selectors before generic selectors so large generic
    /// lists can never evict hostname-specific rules.
    pub fn cosmetic_css_for_page(
        &self,
        page_url: &str,
        paused_domains: &BTreeSet<String>,
        enabled: bool,
    ) -> Option<String> {
        self.cosmetic_plan_for_page(page_url, paused_domains, enabled)
            .css
    }

    /// Returns the lightweight YouTube ad-mitigation script strictly for YouTube video hosts
    /// (`youtube.com`, `www.youtube.com`, `m.youtube.com`, `music.youtube.com`) when adblocking is
    /// enabled and the page is not paused.
    pub fn youtube_mitigation_script(
        &self,
        page_url: &str,
        paused_domains: &BTreeSet<String>,
        enabled: bool,
    ) -> Option<&'static str> {
        if !enabled || Self::is_page_paused(page_url, paused_domains) {
            return None;
        }
        if let Some(ref custom_allow) = self.custom_allow_engine {
            if let Ok(req) = Request::new(page_url, page_url, "document", "get") {
                if custom_allow.check_network_request(&req).should_block() {
                    return None;
                }
            }
        }
        let host = extract_http_host_cow(page_url)?;
        YOUTUBE_VIDEO_HOSTS
            .iter()
            .any(|&yt| host.eq_ignore_ascii_case(yt))
            .then_some(YOUTUBE_MITIGATION_JS)
    }

    /// Returns a compact capped generic cosmetic stylesheet (max 512 selectors) for early
    /// document-start injection so every iframe does not parse thousands of selectors at start.
    pub fn generic_cosmetic_css(&self) -> Option<String> {
        let mut generic: Vec<&str> = self
            .generic_selectors
            .iter()
            .chain(self.custom_generic_selectors.iter())
            .map(String::as_str)
            .filter(|sel| is_safe_css_selector(sel))
            .collect();
        if generic.is_empty() {
            return None;
        }
        generic.sort_unstable();
        generic.dedup();
        generic.truncate(MAX_EARLY_GENERIC_SELECTORS);
        Some(
            generic
                .into_iter()
                .map(|sel| format!("{sel} {{ display: none !important; }}"))
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }

    /// Returns the static YouTube ad-mitigation script for early host-gated document-start injection.
    pub fn youtube_mitigation_js() -> &'static str {
        YOUTUBE_MITIGATION_JS
    }

    /// Returns protected Google domains that must never receive generic cosmetic CSS injection.
    pub fn protected_google_domains() -> &'static [&'static str] {
        PROTECTED_GOOGLE_DOMAINS
    }

    /// Returns the YouTube hosts eligible for the mitigation script.
    pub fn youtube_video_hosts() -> &'static [&'static str] {
        YOUTUBE_VIDEO_HOSTS
    }

    /// Downloads EasyList and EasyPrivacy (required core lists) plus EasyList Turkey (optional
    /// regional list) over HTTPS with timeout, content-type, lossy UTF-8, and size caps, persists
    /// `filters_dir/engine.dat` atomically, and swaps the running engine only after success.
    pub fn refresh_online_lists(&mut self, filters_dir: &Path) -> Result<AdblockRefreshOutcome, String> {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(FETCH_TIMEOUT))
            .https_only(true)
            .proxy(ureq::Proxy::try_from_env())
            .build();
        let agent: ureq::Agent = config.into();

        let mut fetched = Vec::with_capacity(
            CORE_ONLINE_LIST_URLS.len() + OPTIONAL_REGIONAL_LIST_URLS.len(),
        );
        let mut extra_rule_counts = Vec::new();
        for &url in CORE_ONLINE_LIST_URLS {
            let body = fetch_list_https(&agent, url)?;
            let count = validate_online_filter_list(&body, url)?;
            fetched.push(body);
            extra_rule_counts.push(count);
        }
        let mut regional_failed = false;
        for &url in OPTIONAL_REGIONAL_LIST_URLS {
            match fetch_list_https(&agent, url).and_then(|body| {
                let count = validate_online_filter_list(&body, url)?;
                Ok((body, count))
            }) {
                Ok((body, count)) => {
                    fetched.push(body);
                    extra_rule_counts.push(count);
                }
                Err(_) => {
                    regional_failed = true;
                }
            }
        }

        let rule_count = self.rebuild_and_persist_with_counts(
            filters_dir,
            &fetched,
            Some(&extra_rule_counts),
            CACHE_FLAG_ONLINE,
        )?;
        let warning = regional_failed.then(|| {
            "EasyList Turkey indirilemedi; temel listeler güncellendi.".to_string()
        });
        Ok(AdblockRefreshOutcome {
            rule_count,
            warning,
        })
    }

    #[cfg(test)]
    fn rebuild_and_persist(
        &mut self,
        filters_dir: &Path,
        extra_lists: &[String],
    ) -> Result<usize, String> {
        self.rebuild_and_persist_with_counts(filters_dir, extra_lists, None, CACHE_FLAG_ONLINE)
    }

    fn rebuild_and_persist_with_counts(
        &mut self,
        filters_dir: &Path,
        extra_lists: &[String],
        precounted: Option<&[usize]>,
        cache_flags: u32,
    ) -> Result<usize, String> {
        let mut all_lists = Vec::with_capacity(1 + extra_lists.len());
        all_lists.push(BUNDLED_RULES);
        let mut total_rules = count_parsed_rules(BUNDLED_RULES);

        for (idx, list) in extra_lists.iter().enumerate() {
            if let Some(counts) = precounted.and_then(|c| c.get(idx)) {
                total_rules += *counts;
            } else {
                total_rules += validate_filter_list(list, "filter list")?;
            }
            all_lists.push(list.as_str());
        }

        let new_engine = build_engine(&all_lists, false);
        let new_generic = compute_generic_selectors(&new_engine);
        let encoded = encode_cache(&new_engine.serialize(), &new_generic, cache_flags);
        let cache_path = filters_dir.join(ENGINE_CACHE_FILE);
        atomic_write_bytes(&cache_path, &encoded)
            .map_err(|err| format!("failed to persist filter cache: {err}"))?;

        self.engine = Arc::new(new_engine);
        self.generic_selectors = Arc::new(new_generic);
        self.cache_bundled_hash_stale = false;
        Ok(total_rules)
    }
}

fn attach_default_redirect_resources(engine: &mut Engine) {
    // Minimal safe neutered redirect resources (no executable ad logic).
    let resources = [
        Resource {
            name: "noopjs".to_string(),
            aliases: vec!["noop.js".to_string(), "empty".to_string()],
            kind: ResourceType::Mime(MimeType::ApplicationJavascript),
            // "(function(){})();"
            content: "KGZ1bmN0aW9uKCl7fSkoKTs=".to_string(),
            dependencies: Vec::new(),
            permission: PermissionMask::default(),
        },
        Resource {
            name: "noopcss".to_string(),
            aliases: vec!["noop.css".to_string()],
            kind: ResourceType::Mime(MimeType::TextCss),
            content: String::new(),
            dependencies: Vec::new(),
            permission: PermissionMask::default(),
        },
        Resource {
            name: "nooptext".to_string(),
            aliases: vec!["noop.txt".to_string()],
            kind: ResourceType::Mime(MimeType::TextPlain),
            content: String::new(),
            dependencies: Vec::new(),
            permission: PermissionMask::default(),
        },
        Resource {
            name: "1x1.gif".to_string(),
            aliases: vec!["1x1-transparent.gif".to_string()],
            kind: ResourceType::Mime(MimeType::ImageGif),
            content: "R0lGODlhAQABAAAAACH5BAEKAAEALAAAAAABAAEAAAICTAEAOw==".to_string(),
            dependencies: Vec::new(),
            permission: PermissionMask::default(),
        },
        Resource {
            name: "2x2.png".to_string(),
            aliases: vec!["2x2-transparent.png".to_string()],
            kind: ResourceType::Mime(MimeType::ImagePng),
            content: "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAC0lEQVQI12NgAAIAAAUAAeImBZsAAAAASUVORK5CYII=".to_string(),
            dependencies: Vec::new(),
            permission: PermissionMask::default(),
        },
    ];
    engine.use_resources(resources);
}

fn parse_data_uri_redirect(data_uri: &str) -> Option<AdblockRedirect> {
    let rest = data_uri.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let is_b64 = meta.ends_with(";base64");
    let mime = meta
        .strip_suffix(";base64")
        .unwrap_or(meta)
        .trim();
    let content_type = if mime.is_empty() {
        "application/octet-stream".to_string()
    } else {
        mime.to_string()
    };
    let body = if is_b64 {
        decode_base64_simple(payload)?
    } else {
        payload.as_bytes().to_vec()
    };
    Some(AdblockRedirect { content_type, body })
}

fn decode_base64_simple(input: &str) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if bytes.is_empty() {
        return Some(Vec::new());
    }
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    for chunk in bytes.as_chunks::<4>().0 {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3])?;
                out.push((c << 6) | d);
            }
        }
    }
    Some(out)
}

/// Extracts a clean hostname from a custom `@@` whole-page allow rule (e.g. `||example.com^`,
/// `||example.com/$document`, `||example.com^$generichide`, `https://example.com/`) for the early
/// document-start skip list. Subresource or path/domain-scoped exceptions return `None`.
fn extract_allowlist_domain_from_rule(rule_without_at: &str) -> Option<String> {
    let trimmed = rule_without_at.trim();
    let (body, opts_opt) = match trimmed.split_once('$') {
        Some((b, o)) => (b.trim(), Some(o.trim())),
        None => (trimmed, None),
    };
    if let Some(opts) = opts_opt {
        let mut has_page_level_opt = false;
        for raw_opt in opts.split(',') {
            let opt = raw_opt.trim().to_ascii_lowercase();
            if opt.is_empty() {
                continue;
            }
            if opt.starts_with("domain=") || opt.starts_with("from=") {
                return None;
            }
            if matches!(opt.as_str(), "document" | "elemhide" | "generichide") {
                has_page_level_opt = true;
            }
        }
        if !has_page_level_opt {
            return None;
        }
    }
    let candidate = if let Some(rest) = body.strip_prefix("||") {
        let host_end = rest.find(['^', '/', '?', '#']).unwrap_or(rest.len());
        let host = &rest[..host_end];
        let suffix = &rest[host_end..];
        if !matches!(suffix, "" | "^" | "/" | "^/") {
            return None;
        }
        host
    } else if body.starts_with("http://") || body.starts_with("https://") {
        let parsed = url::Url::parse(body).ok()?;
        if !matches!(parsed.path(), "" | "/")
            || parsed.query().is_some()
            || parsed.fragment().is_some()
        {
            return None;
        }
        return extract_normalized_host(body);
    } else {
        return None;
    };
    normalize_domain_pattern(candidate)
}

fn fetch_list_https(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    let mut response = agent
        .get(url)
        .call()
        .map_err(|err| format!("failed to fetch {url}: {err}"))?;

    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok());
    validate_list_content_type(content_type, url)?;

    response
        .body_mut()
        .with_config()
        .limit(MAX_LIST_BYTES)
        .lossy_utf8(true)
        .read_to_string()
        .map_err(|err| format!("failed to read {url}: {err}"))
}

fn validate_list_content_type(content_type: Option<&str>, source_label: &str) -> Result<(), String> {
    let Some(raw) = content_type else {
        return Ok(());
    };
    let mime = raw
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if matches!(
        mime.as_str(),
        "" | "text/plain" | "application/octet-stream" | "text/x-adblock"
    ) {
        Ok(())
    } else {
        Err(format!(
            "unexpected content-type '{mime}' received from {source_label}"
        ))
    }
}

fn encode_cache(snapshot: &[u8], generic_selectors: &HashSet<String>, flags: u32) -> Vec<u8> {
    let hash = fnv1a_64(BUNDLED_RULES.as_bytes());
    let mut sorted_generic: Vec<&str> = generic_selectors.iter().map(String::as_str).collect();
    sorted_generic.sort_unstable();
    let generic_blob = sorted_generic.join("\n");
    let generic_bytes = generic_blob.as_bytes();
    let generic_len = u32::try_from(generic_bytes.len()).unwrap_or(0);
    let generic_slice = &generic_bytes[..generic_len as usize];

    let mut buf = Vec::with_capacity(CACHE_HEADER_LEN + generic_slice.len() + snapshot.len());
    buf.extend_from_slice(CACHE_MAGIC);
    buf.extend_from_slice(&CACHE_SCHEMA_VERSION.to_le_bytes());
    buf.extend_from_slice(&flags.to_le_bytes());
    buf.extend_from_slice(&hash.to_le_bytes());
    buf.extend_from_slice(&generic_len.to_le_bytes());
    buf.extend_from_slice(generic_slice);
    buf.extend_from_slice(snapshot);
    buf
}

fn decode_cache(bytes: &[u8]) -> Option<(HashSet<String>, &[u8], bool)> {
    if bytes.len() <= CACHE_HEADER_LEN {
        return None;
    }
    if &bytes[..8] != CACHE_MAGIC {
        return None;
    }
    let version = u32::from_le_bytes(bytes[8..12].try_into().ok()?);
    if version != CACHE_SCHEMA_VERSION {
        return None;
    }
    let flags = u32::from_le_bytes(bytes[12..16].try_into().ok()?);
    let stored_hash = u64::from_le_bytes(bytes[16..24].try_into().ok()?);
    let bundled_hash_mismatch = stored_hash != fnv1a_64(BUNDLED_RULES.as_bytes());
    // Invalidate bundled-only caches immediately when bundled rules change;
    // preserve online caches offline while marking them stale so background refresh runs immediately.
    if (flags & CACHE_FLAG_ONLINE) == 0 && bundled_hash_mismatch {
        return None;
    }
    let generic_len = u32::from_le_bytes(bytes[24..28].try_into().ok()?) as usize;
    let generic_end = CACHE_HEADER_LEN.checked_add(generic_len)?;
    if generic_end >= bytes.len() {
        return None;
    }
    let generic_str = std::str::from_utf8(&bytes[CACHE_HEADER_LEN..generic_end]).ok()?;
    let generic_selectors: HashSet<String> = generic_str
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect();
    Some((generic_selectors, &bytes[generic_end..], bundled_hash_mismatch))
}

fn fnv1a_64(data: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in data {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn try_load_cached_engine(cache_path: &Path) -> Option<(Engine, HashSet<String>, bool)> {
    let meta = std::fs::metadata(cache_path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_CACHE_BYTES {
        return None;
    }
    let bytes = std::fs::read(cache_path).ok()?;
    let (generic_selectors, payload, stale_bundled_hash) = decode_cache(&bytes)?;
    let mut engine = Engine::default();
    engine.deserialize(payload).ok()?;
    Some((engine, generic_selectors, stale_bundled_hash))
}

fn build_engine(lists: &[&str], debug: bool) -> Engine {
    let mut filter_set = FilterSet::new(debug);
    let options = ParseOptions::default();
    for list in lists {
        filter_set.add_filter_list((*list).to_string(), options);
    }
    let mut engine = Engine::new_with_filter_set(filter_set);
    attach_default_redirect_resources(&mut engine);
    engine
}

fn compute_generic_selectors(engine: &Engine) -> HashSet<String> {
    engine
        .url_cosmetic_resources(GENERIC_BASELINE_URL)
        .hide_selectors
        .into_iter()
        .map(|sel| sel.trim().to_string())
        .filter(|sel| !sel.is_empty())
        .collect()
}

fn count_parsed_rules(list: &str) -> usize {
    let options = ParseOptions::default();
    list.lines()
        .filter(|line| parse_filter(line, false, options).is_ok())
        .count()
}

fn validate_filter_list(body: &str, source_label: &str) -> Result<usize, String> {
    let trimmed = body.strip_prefix('\u{feff}').unwrap_or(body).trim_start();
    if trimmed.is_empty() {
        return Err(format!("empty filter list received from {source_label}"));
    }
    if trimmed.starts_with('<') {
        return Err(format!(
            "unexpected HTML/XML response received from {source_label}"
        ));
    }
    let count = count_parsed_rules(trimmed);
    if count == 0 {
        return Err(format!("no valid filter rules found in {source_label}"));
    }
    Ok(count)
}

fn starts_with_ascii_ci(haystack: &str, prefix: &str) -> bool {
    haystack
        .as_bytes()
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
}

fn validate_online_filter_list(body: &str, source_label: &str) -> Result<usize, String> {
    let trimmed = body.strip_prefix('\u{feff}').unwrap_or(body).trim_start();
    if trimmed.is_empty() {
        return Err(format!("empty filter list received from {source_label}"));
    }
    if trimmed.starts_with('<') || trimmed.starts_with('{') || trimmed.starts_with('[') {
        let first_line = trimmed.lines().next().unwrap_or("");
        if !starts_with_ascii_ci(first_line.trim_start(), "[adblock") {
            return Err(format!(
                "unexpected non-filter response received from {source_label}"
            ));
        }
    }
    let has_adblock_header = trimmed
        .lines()
        .take(20)
        .any(|line| starts_with_ascii_ci(line.trim_start(), "[adblock"));
    if !has_adblock_header {
        return Err(format!(
            "missing [Adblock header in filter list from {source_label}"
        ));
    }
    let count = count_parsed_rules(trimmed);
    if count < MIN_ONLINE_LIST_RULES {
        return Err(format!(
            "filter list from {source_label} has too few rules ({count} < {MIN_ONLINE_LIST_RULES})"
        ));
    }
    Ok(count)
}

fn normalize_resource_type(resource_type: &str) -> Cow<'_, str> {
    let trimmed = resource_type.trim();
    if trimmed.eq_ignore_ascii_case("fetch") {
        return Cow::Borrowed("xmlhttprequest");
    }
    if trimmed.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(trimmed.to_ascii_lowercase())
    } else {
        Cow::Borrowed(trimmed)
    }
}

/// Zero-allocation fast path extracting a pure-ASCII DNS host slice from a standard
/// `http://`, `https://` (and optionally `ws://`, `wss://`) URL. Falls back (`None`) for
/// IPv4/IPv6, IDN/non-ASCII, percent-encoding, userinfo, or unusual syntax so the caller
/// can delegate to full WHATWG [`Url::parse`] + [`Host::parse`].
fn extract_ascii_host_slice(url_str: &str, allow_ws: bool) -> Option<&str> {
    let trimmed = url_str.trim();
    let rest = if starts_with_ascii_ci(trimmed, "https://") {
        &trimmed[8..]
    } else if starts_with_ascii_ci(trimmed, "http://") {
        &trimmed[7..]
    } else if allow_ws && starts_with_ascii_ci(trimmed, "wss://") {
        &trimmed[6..]
    } else if allow_ws && starts_with_ascii_ci(trimmed, "ws://") {
        &trimmed[5..]
    } else {
        return None;
    };
    let auth_end = rest
        .as_bytes()
        .iter()
        .position(|&b| matches!(b, b'/' | b'?' | b'#' | b'\\'))
        .unwrap_or(rest.len());
    let authority = &rest[..auth_end];
    if authority.is_empty()
        || !authority.is_ascii()
        || authority.as_bytes().iter().any(|&b| matches!(b, b'@' | b'%' | b'[' | b']'))
    {
        return None;
    }
    let host_part = match authority.split_once(':') {
        Some((h, port)) => {
            if port.is_empty()
                || !port.bytes().all(|b| b.is_ascii_digit())
                || port.parse::<u16>().is_err()
            {
                return None;
            }
            h
        }
        None => authority,
    };
    let host = host_part.strip_suffix('.').unwrap_or(host_part);
    is_fast_ascii_dns_host(host).then_some(host)
}

fn is_fast_ascii_dns_host(host: &str) -> bool {
    if host.is_empty()
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
    {
        return false;
    }
    // Defer numeric-TLD hosts (e.g. IPv4 / shorthand IP) to `url::Host::parse` for exact normalization.
    let last_label = host.rsplit('.').next().unwrap_or(host);
    !last_label
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_digit)
}

fn extract_http_host_cow(url_str: &str) -> Option<Cow<'_, str>> {
    if let Some(fast) = extract_ascii_host_slice(url_str, false) {
        return Some(Cow::Borrowed(fast));
    }
    extract_normalized_host(url_str).map(Cow::Owned)
}

fn extract_request_host_cow(url_str: &str) -> Option<Cow<'_, str>> {
    if let Some(fast) = extract_ascii_host_slice(url_str, true) {
        return Some(Cow::Borrowed(fast));
    }
    extract_request_host(url_str).map(Cow::Owned)
}

fn normalize_domain_pattern_cow(raw: &str) -> Option<Cow<'_, str>> {
    let trimmed = raw.trim_matches(|c: char| c.is_whitespace() || c == '.');
    let candidate = trimmed.strip_prefix("*.").unwrap_or(trimmed);
    if is_fast_ascii_dns_host(candidate) {
        return Some(Cow::Borrowed(candidate));
    }
    parse_normalized_host(candidate).map(Cow::Owned)
}

fn extract_normalized_host(url_str: &str) -> Option<String> {
    let domain = extract_domain(url_str)?;
    normalize_host(&domain)
}

fn extract_request_host(url_str: &str) -> Option<String> {
    let parsed = Url::parse(url_str.trim()).ok()?;
    match parsed.scheme() {
        "http" | "https" | "ws" | "wss" => parsed.host_str().and_then(normalize_host),
        _ => None,
    }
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

fn strip_www_prefix_ascii_ci(host: &str) -> &str {
    if starts_with_ascii_ci(host, "www.") && host[4..].contains('.') {
        &host[4..]
    } else {
        host
    }
}

fn host_matches_domain_ascii_ci(host: &str, domain: &str) -> bool {
    let hb = host.as_bytes();
    let db = domain.as_bytes();
    hb.eq_ignore_ascii_case(db)
        || (hb.len() > db.len()
            && hb[hb.len() - db.len() - 1] == b'.'
            && hb[hb.len() - db.len()..].eq_ignore_ascii_case(db))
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
    fn adblock_service_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<AdblockService>();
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

        // Verify uppercase / "fetch" resource_type maps to xmlhttprequest rules.
        let fetch_block = service.check_request(
            "https://www.youtube.com/youtubei/v1/log_event?foo=1",
            "https://www.youtube.com/watch?v=1",
            "FETCH",
            &paused,
            true,
        );
        assert!(fetch_block.blocked, "expected FETCH resource type to match $xmlhttprequest");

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
    fn protected_google_endpoints_are_never_blocked_including_websockets_and_spoofs_rejected() {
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
            "wss://aisandbox-pa.googleapis.com/ws",
            "wss://labs.google/live",
            "ws://accounts.google.com/socket",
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
            "wss://evil-labs.google/ws",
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

        for auth_url in [
            "https://accounts.youtube.com/accounts/CheckConnection",
            "https://consent.youtube.com/save",
            "https://consent.google.com/m",
            "https://myaccount.google.com/security",
        ] {
            assert!(AdblockService::is_protected_google_endpoint(auth_url));
            assert!(
                !service
                    .check_request(
                        "https://evil-labs.google/script.js",
                        auth_url,
                        "script",
                        &paused,
                        true,
                    )
                    .blocked
            );
        }
    }

    #[test]
    fn custom_allow_rule_suppresses_cosmetic_hiding() {
        let mut service = AdblockService::from_rules_for_test(&[
            "trusted.example##.promo-banner",
            "other.example##.promo-banner",
        ]);
        service.apply_custom_rules(&["@@||trusted.example^".to_string()]);
        let empty = BTreeSet::new();
        assert_eq!(
            service.cosmetic_css_for_page("https://trusted.example/page", &empty, true),
            None
        );
        assert!(
            service
                .cosmetic_css_for_page("https://other.example/page", &empty, true)
                .is_some()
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
    fn cosmetic_css_hides_ad_slots_isolated_per_rule_and_respects_guards() {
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
        let lines: Vec<&str> = css.lines().collect();
        assert_eq!(lines.len(), 2, "expected one isolated CSS rule per selector: {css}");
        assert!(lines.contains(&"#top-ad { display: none !important; }"));
        assert!(lines.contains(&".ad-banner-slot { display: none !important; }"));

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
    fn cosmetic_css_prioritizes_site_specific_selectors_over_generic_flood() {
        let mut rules = Vec::with_capacity(MAX_COSMETIC_SELECTORS + 151);
        for i in 0..(MAX_COSMETIC_SELECTORS + 150) {
            rules.push(format!("##a[href*=\"aaa-generic-ad-{i:04}\"]"));
        }
        rules.push("youtube.com##ytd-ad-slot-renderer".to_string());
        let refs: Vec<&str> = rules.iter().map(String::as_str).collect();
        let service = AdblockService::from_rules_for_test(&refs);
        let empty = BTreeSet::new();

        let css = service
            .cosmetic_css_for_page("https://www.youtube.com/watch?v=1", &empty, true)
            .expect("expected cosmetic CSS");
        let lines: Vec<&str> = css.lines().collect();
        assert_eq!(lines.len(), MAX_COSMETIC_SELECTORS);
        assert_eq!(
            lines[0],
            "ytd-ad-slot-renderer { display: none !important; }",
            "site-specific selector must come before generic selectors"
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
        for i in 0..(MAX_COSMETIC_SELECTORS + 200) {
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
        assert_eq!(huge_css.lines().count(), MAX_COSMETIC_SELECTORS);
        assert!(huge_css
            .lines()
            .all(|line| line.ends_with(" { display: none !important; }") && !line.contains(", ")));
    }

    #[test]
    fn youtube_mitigation_script_scoped_strictly_and_hardened() {
        let service = AdblockService::from_rules_for_test(&[]);
        let empty = BTreeSet::new();

        for yt_url in [
            "https://www.youtube.com/watch?v=abc",
            "https://youtube.com/",
            "https://m.youtube.com/watch?v=abc",
            "https://music.youtube.com/watch?v=abc",
        ] {
            let script = service
                .youtube_mitigation_script(yt_url, &empty, true)
                .unwrap_or_else(|| panic!("expected script for {yt_url}"));
            assert!(!script.contains(".video-ads.ytp-ad-module"));
            assert!(!script.contains("offsetParent"));
            assert!(!script.contains("currentTime = video.duration"));
            assert!(script.contains("movie_player"));
            assert!(script.contains("ytp-live"));
            assert!(script.contains("ad-interrupting"));
            assert!(script.contains("savedVideo"));
            assert!(script.contains("aria-hidden"));
            assert_eq!(
                service.youtube_mitigation_script(yt_url, &empty, false),
                None
            );
        }

        for other_url in [
            "https://studio.youtube.com/",
            "https://accounts.youtube.com/",
            "https://consent.youtube.com/",
            "https://developers.youtube.com/",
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
    fn snapshot_cache_persists_validates_baseline_hash_and_recovers_from_corruption() {
        let dir = temp_dir("snapshot_cache");
        let cache_file = dir.join("engine.dat");
        assert!(!cache_file.exists());

        let first = AdblockService::from_bundled_or_cache(&dir);
        assert!(cache_file.is_file(), "expected engine.dat to be created");
        let raw_cache = std::fs::read(&cache_file).unwrap();
        assert_eq!(&raw_cache[..8], CACHE_MAGIC);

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

        // Write a syntactically valid bundled-only snapshot with a stale baseline hash; must trigger rebuild.
        let custom_engine = build_engine(&["||stale-custom.example^"], false);
        let stale_payload = custom_engine.serialize();
        let mut stale_buf = Vec::with_capacity(CACHE_HEADER_LEN + stale_payload.len());
        stale_buf.extend_from_slice(CACHE_MAGIC);
        stale_buf.extend_from_slice(&CACHE_SCHEMA_VERSION.to_le_bytes());
        stale_buf.extend_from_slice(&0u32.to_le_bytes()); // bundled-only
        stale_buf.extend_from_slice(&(fnv1a_64(BUNDLED_RULES.as_bytes()) ^ 0xDEAD).to_le_bytes());
        stale_buf.extend_from_slice(&0u32.to_le_bytes()); // generic len = 0
        stale_buf.extend_from_slice(&stale_payload);
        std::fs::write(&cache_file, &stale_buf).unwrap();

        let rebuilt = AdblockService::from_bundled_or_cache(&dir);
        assert!(
            !rebuilt
                .check_request(
                    "https://stale-custom.example/a.js",
                    "https://news.example.com/",
                    "script",
                    &paused,
                    true,
                )
                .blocked,
            "stale bundled-only engine.dat with mismatched baseline hash must not be loaded"
        );

        // Write an online-flagged snapshot with a DIFFERENT bundled hash; must be PRESERVED!
        let mut online_buf = Vec::with_capacity(CACHE_HEADER_LEN + stale_payload.len());
        online_buf.extend_from_slice(CACHE_MAGIC);
        online_buf.extend_from_slice(&CACHE_SCHEMA_VERSION.to_le_bytes());
        online_buf.extend_from_slice(&CACHE_FLAG_ONLINE.to_le_bytes());
        online_buf.extend_from_slice(&(fnv1a_64(BUNDLED_RULES.as_bytes()) ^ 0xBEEF).to_le_bytes());
        online_buf.extend_from_slice(&0u32.to_le_bytes());
        online_buf.extend_from_slice(&stale_payload);
        std::fs::write(&cache_file, &online_buf).unwrap();

        let preserved = AdblockService::from_bundled_or_cache(&dir);
        assert!(
            preserved
                .check_request(
                    "https://stale-custom.example/a.js",
                    "https://news.example.com/",
                    "script",
                    &paused,
                    true,
                )
                .blocked,
            "downloaded online cache must survive bundled rules hash changes"
        );
        assert!(
            preserved.needs_refresh(),
            "online cache with mismatched bundled hash must flag immediate background refresh"
        );
        assert!(
            rebuilt
                .check_request(
                    "https://googleads.g.doubleclick.net/pagead/id",
                    "https://news.example.com/",
                    "script",
                    &paused,
                    true,
                )
                .blocked
        );
        assert_ne!(std::fs::read(&cache_file).unwrap(), stale_buf);

        // Corrupt bytes must fall back cleanly and replace cache file.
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
        assert_ne!(
            std::fs::read(&cache_file).unwrap(),
            b"CORRUPT_TRUNCATED_ENGINE_DAT"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn online_validation_rejects_bad_content_types_missing_headers_and_tiny_lists() {
        assert!(validate_list_content_type(None, "test").is_ok());
        assert!(validate_list_content_type(Some("text/plain; charset=utf-8"), "test").is_ok());
        assert!(validate_list_content_type(Some("TEXT/PLAIN"), "test").is_ok());
        assert!(validate_list_content_type(Some("application/octet-stream"), "test").is_ok());
        assert!(validate_list_content_type(Some("text/x-adblock; charset=utf-8"), "test").is_ok());
        assert!(validate_list_content_type(Some("text/html; charset=utf-8"), "test").is_err());
        assert!(validate_list_content_type(Some("application/json"), "test").is_err());
        assert!(validate_list_content_type(Some("application/xml"), "test").is_err());

        assert!(validate_online_filter_list("", "test").is_err());
        assert!(validate_online_filter_list("<!DOCTYPE html><html>err</html>", "test").is_err());
        assert!(validate_online_filter_list("{\"error\":\"rate limited\"}", "test").is_err());
        assert!(validate_online_filter_list("/", "test").is_err());
        assert!(validate_online_filter_list("||example.com^\n", "test").is_err());

        let mut tiny_with_header = String::from("[Adblock Plus 2.0]\n");
        tiny_with_header.push_str("||only-one.example^\n");
        assert!(validate_online_filter_list(&tiny_with_header, "test").is_err());

        let mut valid_online = String::from("[Adblock Plus 2.0]\n! Title: Test\n");
        for i in 0..MIN_ONLINE_LIST_RULES {
            valid_online.push_str(&format!("||tracker-{i}.example^\n"));
        }
        assert!(validate_online_filter_list(&valid_online, "test").is_ok());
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
        assert!(!yt_css.contains(".video-ads.ytp-ad-module"), "got: {yt_css}");
        assert!(yt_css.contains(".ytp-ad-image-overlay"), "got: {yt_css}");

        assert_eq!(
            service.cosmetic_css_for_page("https://accounts.google.com/", &paused, true),
            None
        );
        assert_eq!(
            service.cosmetic_css_for_page("https://labs.google/fx/tools/flow", &paused, true),
            None
        );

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
        assert!(
            base_count >= 150,
            "expected solid baseline ruleset, got {base_count}"
        );

        let html_err =
            service.rebuild_and_persist(&dir, &["<!DOCTYPE html><html>err</html>".to_string()]);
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

        let blocker_file = dir.join("not_a_dir");
        std::fs::write(&blocker_file, b"file").unwrap();
        let write_err = service.rebuild_and_persist(
            &blocker_file,
            &["||should-not-activate.example^".to_string()],
        );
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

    #[test]
    fn wave2_custom_rules_and_weekly_auto_refresh() {
        assert!(AdblockService::should_auto_refresh(0, 100));
        assert!(!AdblockService::should_auto_refresh(1_000, 1_000 + 7 * 86_400 - 1));
        assert!(AdblockService::should_auto_refresh(1_000, 1_000 + 7 * 86_400));
        assert!(!AdblockService::should_auto_refresh(5_000, 1_000));

        let dir = temp_dir("custom_rules");
        let rules = vec![
            "! comment".to_string(),
            "||user-blocked.example^".to_string(),
            "@@||doubleclick.net^".to_string(),
            "news.example##.user-banner".to_string(),
        ];
        let mut service = AdblockService::from_cache_with_custom_rules(&dir, &rules);
        let paused = BTreeSet::new();

        assert!(
            service
                .check_request(
                    "https://user-blocked.example/ad.js",
                    "https://news.example/",
                    "script",
                    &paused,
                    true
                )
                .blocked
        );
        assert!(
            !service
                .check_request(
                    "https://googleads.g.doubleclick.net/pagead/id",
                    "https://news.example/",
                    "script",
                    &paused,
                    true
                )
                .blocked
        );
        let css = service
            .cosmetic_css_for_page("https://news.example/", &paused, true)
            .expect("expected custom cosmetic rule");
        assert!(css.contains(".user-banner"));

        service.apply_custom_rules(&[]);
        assert!(
            !service
                .check_request(
                    "https://user-blocked.example/ad.js",
                    "https://news.example/",
                    "script",
                    &paused,
                    true
                )
                .blocked
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wave2_redirect_resources_cosmetic_exceptions_generichide_and_early_cap() {
        let mut service = AdblockService::from_rules_for_test(&[
            "||ads.example/script.js$redirect=noopjs",
            "||ads.example/pixel.gif$redirect=1x1.gif",
            "##div[data-generic-ad]",
            "site.example##.site-specific-ad",
            "@@||generichide.example^$generichide",
            "generichide.example##.only-site-ad",
        ]);
        let paused = BTreeSet::new();

        let js_dec = service.check_request(
            "https://ads.example/script.js",
            "https://site.example/",
            "script",
            &paused,
            true,
        );
        assert!(js_dec.blocked);
        let js_redir = js_dec.redirect.expect("expected noopjs redirect");
        assert_eq!(js_redir.content_type, "application/javascript");
        assert!(!js_redir.body.is_empty());

        let gif_dec = service.check_request(
            "https://ads.example/pixel.gif",
            "https://site.example/",
            "image",
            &paused,
            true,
        );
        assert!(gif_dec.blocked);
        let gif_redir = gif_dec.redirect.expect("expected 1x1.gif redirect");
        assert_eq!(gif_redir.content_type, "image/gif");
        assert!(gif_redir.body.starts_with(b"GIF89a"));

        // Baseline page gets both site-specific and generic selectors before exceptions.
        let base_plan = service.cosmetic_plan_for_page("https://site.example/page", &paused, true);
        let base_css = base_plan.css.expect("expected baseline CSS");
        assert!(base_css.contains(".site-specific-ad"));
        assert!(base_css.contains("div[data-generic-ad]"));

        // $generichide suppresses generic selectors and signals early CSS removal while keeping site-specific.
        let gh_plan =
            service.cosmetic_plan_for_page("https://generichide.example/page", &paused, true);
        assert!(gh_plan.remove_early_css);
        let gh_css = gh_plan.css.expect("site-specific rule should remain");
        assert!(gh_css.contains(".only-site-ad"));
        assert!(!gh_css.contains("div[data-generic-ad]"));

        // Custom #@# cosmetic exception removes both site-specific and generic selectors.
        service.apply_custom_rules(&[
            "site.example#@#.site-specific-ad".to_string(),
            "site.example#@#div[data-generic-ad]".to_string(),
            "@@||allowlisted.example^".to_string(),
        ]);
        assert_eq!(
            service.custom_allowlisted_domains(),
            &["allowlisted.example".to_string()]
        );
        let ex_plan = service.cosmetic_plan_for_page("https://site.example/page", &paused, true);
        assert!(ex_plan.remove_early_css);
        assert!(ex_plan.css.is_none());

        // Early generic cosmetic CSS caps at 512 selectors.
        let mut many = Vec::new();
        for i in 0..700 {
            many.push(format!("##div[data-ad-slot=\"{i}\"]"));
        }
        let many_refs: Vec<&str> = many.iter().map(String::as_str).collect();
        let big = AdblockService::from_rules_for_test(&many_refs);
        let early = big.generic_cosmetic_css().unwrap();
        assert_eq!(early.lines().count(), MAX_EARLY_GENERIC_SELECTORS);
    }

    #[test]
    fn fast_ascii_host_and_resource_type_paths_avoid_allocations_and_keep_idn_parity() {
        assert!(matches!(
            extract_request_host_cow("https://ACCOUNTS.GOOGLE.COM:443/o/oauth2/auth"),
            Some(Cow::Borrowed("ACCOUNTS.GOOGLE.COM"))
        ));
        assert!(matches!(
            extract_http_host_cow("https://WWW.Example.COM./article?x=1"),
            Some(Cow::Borrowed("WWW.Example.COM"))
        ));
        assert!(matches!(
            normalize_domain_pattern_cow("*.Example.COM."),
            Some(Cow::Borrowed("Example.COM"))
        ));
        assert!(matches!(
            normalize_resource_type("script"),
            Cow::Borrowed("script")
        ));
        assert!(matches!(
            normalize_resource_type("FETCH"),
            Cow::Borrowed("xmlhttprequest")
        ));
        assert_eq!(normalize_resource_type("Image").as_ref(), "image");

        // Non-ASCII IDN falls back seamlessly to punycode normalization and matches ASCII punycode.
        let mut paused = BTreeSet::new();
        paused.insert("münchen.de".to_string());
        assert!(AdblockService::is_page_paused(
            "https://www.xn--mnchen-3ya.de/news",
            &paused
        ));
        assert!(AdblockService::is_page_paused(
            "https://sub.MÜNCHEN.DE/news",
            &paused
        ));
        assert!(!AdblockService::is_page_paused(
            "https://evilmünchen.de/news",
            &paused
        ));

        // IPv4 & IPv6 still normalize cleanly via fallback.
        let mut ip_paused = BTreeSet::new();
        ip_paused.insert("127.0.0.1".to_string());
        assert!(AdblockService::is_page_paused("http://127.0.0.1:8080/app", &ip_paused));

        // Out-of-range port and double trailing dot must not pass the fast-path slice extractor.
        assert_eq!(extract_ascii_host_slice("https://example.com:99999/a", false), None);
        assert_eq!(extract_ascii_host_slice("https://example.com../a", false), None);
        assert_eq!(
            extract_ascii_host_slice("https://example.com.:443/a", false),
            Some("example.com")
        );
    }

    #[test]
    fn allowlist_domain_extraction_only_accepts_whole_page_exceptions() {
        assert_eq!(
            extract_allowlist_domain_from_rule("||example.com^"),
            Some("example.com".to_string())
        );
        assert_eq!(
            extract_allowlist_domain_from_rule("||example.com^$generichide"),
            Some("example.com".to_string())
        );
        assert_eq!(
            extract_allowlist_domain_from_rule("||example.com/$document"),
            Some("example.com".to_string())
        );
        assert_eq!(
            extract_allowlist_domain_from_rule("||example.com^$elemhide"),
            Some("example.com".to_string())
        );
        assert_eq!(
            extract_allowlist_domain_from_rule("https://example.com/"),
            Some("example.com".to_string())
        );
        assert_eq!(
            extract_allowlist_domain_from_rule("||youtube.com/api/stats/atr$xmlhttprequest"),
            None
        );
        assert_eq!(
            extract_allowlist_domain_from_rule("||youtube.com/api/stats/atr$document"),
            None
        );
        assert_eq!(
            extract_allowlist_domain_from_rule("||example.com^$xmlhttprequest"),
            None
        );
        assert_eq!(
            extract_allowlist_domain_from_rule("||example.com^$document,domain=other.example"),
            None
        );
        assert_eq!(
            extract_allowlist_domain_from_rule("https://example.com/api/beacon"),
            None
        );
    }

    #[test]
    fn with_custom_rules_updates_off_lock_preserving_base_engine() {
        let base = AdblockService::from_rules_for_test(&["||base-ad.example^"]);
        let updated = base.with_custom_rules(&[
            "||custom-ad.example^".to_string(),
            "@@||base-ad.example^".to_string(),
        ]);
        let paused = BTreeSet::new();

        // Original snapshot remains unchanged.
        assert!(
            base.check_request(
                "https://base-ad.example/script.js",
                "https://news.example/",
                "script",
                &paused,
                true,
            )
            .blocked
        );
        assert!(
            !base
                .check_request(
                    "https://custom-ad.example/ad.js",
                    "https://news.example/",
                    "script",
                    &paused,
                    true,
                )
                .blocked
        );

        // New snapshot applies both custom block & custom allow over shared base engine.
        assert!(
            !updated
                .check_request(
                    "https://base-ad.example/script.js",
                    "https://news.example/",
                    "script",
                    &paused,
                    true,
                )
                .blocked
        );
        assert!(
            updated
                .check_request(
                    "https://custom-ad.example/ad.js",
                    "https://news.example/",
                    "script",
                    &paused,
                    true,
                )
                .blocked
        );
    }

    #[test]
    fn youtube_mitigation_script_respects_custom_allowlist_rules() {
        let base = AdblockService::from_rules_for_test(&[]);
        let paused = BTreeSet::new();

        // Without custom allowlist, YouTube watch URL receives the mitigation script.
        assert!(base
            .youtube_mitigation_script("https://www.youtube.com/watch?v=dQw4w9WgXcQ", &paused, true)
            .is_some());

        // Custom @@||youtube.com^ allowlist must suppress youtube_mitigation_script.
        let allowed = base.with_custom_rules(&["@@||youtube.com^".to_string()]);
        assert!(allowed
            .youtube_mitigation_script("https://www.youtube.com/watch?v=dQw4w9WgXcQ", &paused, true)
            .is_none());
        assert!(allowed
            .youtube_mitigation_script("https://youtube.com/", &paused, true)
            .is_none());
        assert!(allowed
            .youtube_mitigation_script("https://music.youtube.com/watch?v=abc", &paused, true)
            .is_none());

        // Unrelated custom allowlist rule must NOT suppress YouTube mitigation.
        let other_allowed = base.with_custom_rules(&["@@||example.com^".to_string()]);
        assert!(other_allowed
            .youtube_mitigation_script("https://www.youtube.com/watch?v=dQw4w9WgXcQ", &paused, true)
            .is_some());
    }
}
