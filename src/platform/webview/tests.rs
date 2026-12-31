use super::*;
use image::{ImageFormat, Rgba, RgbaImage};
use std::collections::BTreeSet;
use std::io::Cursor;

fn make_synthetic_png(width: u32, height: u32) -> Vec<u8> {
    let mut img = RgbaImage::new(width, height);
    for (x, y, px) in img.enumerate_pixels_mut() {
        let r = ((x * 255) / width.max(1)) as u8;
        let g = ((y * 255) / height.max(1)) as u8;
        let b = (((x + y) * 127) / (width + height).max(1)) as u8;
        *px = Rgba([r, g, b, 255]);
    }
    let mut buf = Vec::new();
    img.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
        .expect("encode synthetic PNG");
    buf
}

#[test]
fn map_resource_context_covers_all_webview2_values() {
    assert_eq!(map_resource_context(1), "document");
    assert_eq!(map_resource_context(2), "stylesheet");
    assert_eq!(map_resource_context(3), "image");
    assert_eq!(map_resource_context(4), "media");
    assert_eq!(map_resource_context(5), "font");
    assert_eq!(map_resource_context(6), "script");
    assert_eq!(map_resource_context(7), "xmlhttprequest");
    assert_eq!(map_resource_context(8), "xmlhttprequest");
    assert_eq!(map_resource_context(0), "other");
    assert_eq!(map_resource_context(9), "other");
    assert_eq!(map_resource_context(10), "other");
    assert_eq!(map_resource_context(11), "websocket");
    assert_eq!(map_resource_context(12), "other");
    assert_eq!(map_resource_context(13), "other");
    assert_eq!(map_resource_context(14), "ping");
    assert_eq!(map_resource_context(15), "csp_report");
    assert_eq!(map_resource_context(16), "other");
    assert_eq!(map_resource_context(999), "other");
}

#[test]
fn resize_preview_jpeg_downscales_and_rejects_corrupt_bytes() {
    let png = make_synthetic_png(800, 600);
    let jpeg = resize_preview_jpeg(&png).expect("valid PNG should resize to JPEG");
    assert!(jpeg.starts_with(&[0xFF, 0xD8, 0xFF]), "JPEG SOI header");
    assert!(
        jpeg.len() < 40 * 1024,
        "preview JPEG must be under 40 KB, got {} bytes",
        jpeg.len()
    );

    let decoded = image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg)
        .expect("decode output JPEG");
    assert!(decoded.width() <= 240, "width {}", decoded.width());
    assert!(decoded.height() <= 140, "height {}", decoded.height());
    assert!(decoded.width() > 0 && decoded.height() > 0);

    let small_png = make_synthetic_png(120, 80);
    let small_jpeg = resize_preview_jpeg(&small_png).expect("small PNG");
    let small_decoded = image::load_from_memory_with_format(&small_jpeg, ImageFormat::Jpeg)
        .expect("decode small JPEG");
    assert_eq!((small_decoded.width(), small_decoded.height()), (120, 80));

    // Also verifies JPEG input (CapturePreview JPEG format) decodes & downscales cleanly.
    let reencoded = resize_preview_jpeg(&jpeg).expect("valid JPEG should resize cleanly");
    assert!(reencoded.starts_with(&[0xFF, 0xD8, 0xFF]));

    assert!(resize_preview_jpeg(b"").is_err());
    assert!(resize_preview_jpeg(b"not a png at all").is_err());
}

#[test]
fn build_cosmetic_inject_js_safely_escapes_special_and_utf8_content() {
    let css = ".ad[data-tr=\"şekerığüöç\"] { display: none !important; }\n/* </script> ' \\ */";
    let js = build_cosmetic_inject_js(css);
    assert!(js.contains("__anvil_cosmetic"));
    assert!(js.contains("if(!r)return;"));
    assert!(!js.contains("</script>"), "raw </script> must not appear");
    assert!(js.contains("şekerığüöç"));
    assert!(js.contains("\\n"));
    assert!(js.contains("\\\""));
}

#[test]
fn build_find_js_encodes_query_safely() {
    assert!(build_find_js("", true).contains("removeAllRanges"));
    let js = build_find_js("a\"b</script>ş", false);
    assert!(!js.contains("</script>"));
    assert!(js.contains("true,true,false,false,false"));
    assert!(build_find_js("hello", true).contains("false,true,false,false,false"));
}

#[test]
fn is_oauth_or_popup_request_distinguishes_oauth_and_popups() {
    assert!(is_oauth_or_popup_request(
        "https://accounts.google.com/o/oauth2/v2/auth",
        false
    ));
    assert!(is_oauth_or_popup_request(
        "https://oauth2.googleapis.com/token",
        false
    ));
    assert!(is_oauth_or_popup_request(
        "https://sub.accounts.google.com/login",
        false
    ));
    assert!(is_oauth_or_popup_request(
        "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
        false
    ));
    assert!(is_oauth_or_popup_request(
        "https://login.live.com/oauth20_authorize.srf",
        false
    ));
    assert!(is_oauth_or_popup_request(
        "https://github.com/login/oauth/authorize",
        false
    ));
    assert!(!is_oauth_or_popup_request(
        "https://github.com/openai/whisper",
        false
    ));
    assert!(is_oauth_or_popup_request(
        "https://appleid.apple.com/auth/authorize",
        false
    ));
    assert!(is_oauth_or_popup_request(
        "https://tenant.us.auth0.com/authorize",
        false
    ));
    assert!(is_oauth_or_popup_request(
        "https://company.okta.com/oauth2/default/v1/authorize",
        false
    ));
    assert!(!is_oauth_or_popup_request(
        "https://evil-okta.com/login",
        false
    ));
    assert!(!is_oauth_or_popup_request(
        "https://auth0.com.evil.com/login",
        false
    ));
    assert!(is_oauth_or_popup_request("https://example.com/popup", true));
    assert!(is_oauth_or_popup_request("about:blank", true));

    // Unsafe schemes must be rejected even with explicit window features.
    assert!(!is_oauth_or_popup_request("javascript:alert(1)", true));
    assert!(!is_oauth_or_popup_request("file:///C:/Windows/win.ini", true));
    assert!(!is_oauth_or_popup_request("data:text/html,<script>", true));
    assert!(!is_safe_popup_or_tab_uri("javascript:alert(1)"));
    assert!(!is_safe_popup_or_tab_uri("file:///C:/secret.txt"));
    assert!(!is_safe_popup_or_tab_uri("data:text/html,hi"));
    assert!(is_safe_popup_or_tab_uri("about:blank"));
    assert!(is_safe_popup_or_tab_uri("https://example.com"));

    assert!(!is_oauth_or_popup_request("https://example.com/article", false));
    assert!(!is_oauth_or_popup_request(
        "https://evil-accounts.google.com/",
        false
    ));
    assert!(!is_oauth_or_popup_request(
        "https://accounts.google.com.evil.com/",
        false
    ));
    assert!(!is_oauth_or_popup_request("about:blank", false));
    assert!(!is_oauth_or_popup_request("not a url", false));

    // Wave 2A [B8]: Payment / SSO hosts & user-initiated popup paths.
    assert!(is_oauth_or_popup_request(
        "https://checkout.stripe.com/c/pay/cs_test_123",
        false
    ));
    assert!(is_oauth_or_popup_request(
        "https://www.paypal.com/checkoutnow?token=abc",
        false
    ));
    assert!(is_oauth_or_popup_request(
        "https://discord.com/oauth2/authorize?client_id=1",
        false
    ));
    assert!(is_oauth_or_popup_request(
        "https://slack.com/oauth/v2/authorize",
        false
    ));
    assert!(is_oauth_or_popup_request(
        "https://steamcommunity.com/openid/login",
        false
    ));
    assert!(is_oauth_or_popup_request(
        "https://idmsa.apple.com/appleauth/auth/signin",
        false
    ));
    assert!(is_oauth_or_popup_request(
        "https://acs.bank.example/3ds/challenge",
        false
    ));
    assert!(is_oauth_or_popup_request_ex(
        "https://shop.example.com/checkout/pay",
        false,
        true
    ));
    assert!(!is_oauth_or_popup_request_ex(
        "https://shop.example.com/checkout/pay",
        false,
        false
    ));
    assert!(is_oauth_or_popup_request_ex(
        "https://sso.corp.example/oauth/authorize",
        false,
        true
    ));
}

#[test]
fn urls_equivalent_strips_fragments_for_document_classification() {
    assert!(urls_equivalent(
        "https://app.example.com/dashboard#section-2",
        "https://app.example.com/dashboard"
    ));
    assert!(urls_equivalent(
        "https://app.example.com/callback#access_token=xyz",
        "https://app.example.com/callback#other"
    ));
    assert!(!urls_equivalent(
        "https://app.example.com/a#same",
        "https://app.example.com/b#same"
    ));
    assert_eq!(
        classify_document_request(
            "https://app.example.com/dashboard",
            "https://prev.example.com/",
            Some("https://app.example.com/dashboard#section-2"),
            true
        ),
        ("document", "https://app.example.com/dashboard")
    );
}

#[test]
fn classify_document_request_separates_main_nav_from_iframes() {
    assert_eq!(
        classify_document_request(
            "https://news.example.com",
            "",
            Some("https://news.example.com"),
            true
        ),
        ("document", "https://news.example.com")
    );
    assert_eq!(
        classify_document_request(
            "https://news.example.com/",
            "https://prev.example.com/",
            Some("https://news.example.com"),
            true
        ),
        ("document", "https://news.example.com/")
    );
    assert_eq!(
        classify_document_request(
            "https://ads.tracker.test/frame",
            "https://paused.example.com/",
            None,
            true
        ),
        ("subdocument", "https://paused.example.com/")
    );
    assert_eq!(
        classify_document_request(
            "https://accounts.google.com/login",
            "https://other.example.com/",
            None,
            false
        ),
        ("document", "https://accounts.google.com/login")
    );
}

#[cfg(windows)]
#[test]
fn map_resource_context_matches_webview2_constants() {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_CSP_VIOLATION_REPORT,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_OTHER,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST,
    };
    assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT.0), "document");
    assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET.0), "stylesheet");
    assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE.0), "image");
    assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA.0), "media");
    assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT.0), "font");
    assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT.0), "script");
    assert_eq!(
        map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST.0),
        "xmlhttprequest"
    );
    assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH.0), "xmlhttprequest");
    assert_eq!(
        map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET.0),
        "websocket"
    );
    assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING.0), "ping");
    assert_eq!(
        map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_CSP_VIOLATION_REPORT.0),
        "csp_report"
    );
    assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL.0), "other");
    assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_OTHER.0), "other");
}

#[test]
fn should_navigate_on_wake_uses_url_equivalence() {
    assert!(!should_navigate_on_wake("https://example.com/", "https://example.com"));
    assert!(!should_navigate_on_wake("https://example.com", "https://example.com/"));
    assert!(!should_navigate_on_wake("https://example.com/page", ""));
    assert!(should_navigate_on_wake("", "https://example.com/"));
    assert!(should_navigate_on_wake(
        "https://example.com/a",
        "https://example.com/b"
    ));
}

#[test]
fn home_web_message_security_guards_block_external_origins() {
    assert!(is_allowed_home_message_source(true, ""));
    assert!(is_allowed_home_message_source(true, "   "));
    assert!(is_allowed_home_message_source(true, "about:blank"));
    assert!(is_allowed_home_message_source(true, "ABOUT:BLANK"));

    assert!(!is_allowed_home_message_source(false, ""));
    assert!(!is_allowed_home_message_source(false, "about:blank"));
    assert!(!is_allowed_home_message_source(true, "https://example.com/"));
    assert!(!is_allowed_home_message_source(true, "http://localhost:8080/"));
    assert!(!is_allowed_home_message_source(true, "file:///C:/evil.html"));

    assert!(is_http_or_https_url("http://example.com"));
    assert!(is_http_or_https_url("HTTPS://EXAMPLE.COM/path"));
    assert!(!is_http_or_https_url("about:blank"));
    assert!(!is_http_or_https_url("anvil://home"));
    assert!(!is_http_or_https_url(""));

    // Initial empty/about:blank navigation and NavigateToString's data:text/html;base64,...
    // both keep is_home_page = true while consuming pending_home_loads only on data: URL.
    let nav_str_uri = "data:text/html;charset=utf-8;base64,PCFET0NUWVBFIGh0bWw+";
    assert!(is_navigate_to_string_data_url(nav_str_uri));
    assert!(is_navigate_to_string_data_url("DATA:TEXT/HTML;BASE64,PGh0bWw+"));
    assert!(!is_navigate_to_string_data_url("data:text/html,<script>x</script>"));
    assert!(!is_navigate_to_string_data_url("https://example.com/"));

    assert_eq!(
        update_home_flag_on_nav_starting("about:blank", true, 1),
        (true, 1)
    );
    assert_eq!(
        update_home_flag_on_nav_starting("about:blank", true, 0),
        (true, 0)
    );
    assert_eq!(
        update_home_flag_on_nav_starting("ABOUT:BLANK", false, 1),
        (true, 1)
    );
    assert_eq!(
        update_home_flag_on_nav_starting("", true, 0),
        (true, 0)
    );
    assert_eq!(
        update_home_flag_on_nav_starting(nav_str_uri, true, 1),
        (true, 0)
    );
    // Rapid double navigate_to_html consumes pending_home_loads one at a time.
    let (h_d1, p_d1) = update_home_flag_on_nav_starting(nav_str_uri, true, 2);
    assert_eq!((h_d1, p_d1), (true, 1));
    let (h_d2, p_d2) = update_home_flag_on_nav_starting(nav_str_uri, h_d1, p_d1);
    assert_eq!((h_d2, p_d2), (true, 0));
    // Unarmed base64 data: navigation (pending == 0) must reset to false!
    assert_eq!(
        update_home_flag_on_nav_starting(nav_str_uri, true, 0),
        (false, 0)
    );
    assert_eq!(
        update_home_flag_on_nav_starting(nav_str_uri, false, 0),
        (false, 0)
    );
    // Once on an external page (is_home_page == false), about:blank stays false.
    assert_eq!(
        update_home_flag_on_nav_starting("about:blank", false, 0),
        (false, 0)
    );
    assert_eq!(
        update_home_flag_on_nav_starting("", false, 0),
        (false, 0)
    );
    for other in [
        "https://example.com/",
        "http://localhost:8080/",
        "data:text/html,<script>x</script>",
        "file:///C:/evil.html",
        "blob:https://example.com/123",
    ] {
        assert_eq!(
            update_home_flag_on_nav_starting(other, true, 1),
            (false, 0),
            "uri={other}"
        );
        assert_eq!(
            update_home_flag_on_nav_starting(other, true, 0),
            (false, 0),
            "uri={other}"
        );
        assert_eq!(
            update_home_flag_on_nav_starting(other, false, 0),
            (false, 0),
            "uri={other}"
        );
    }
    // Initial home load stays home; navigating to https resets it;
    // subsequent about:blank stays false.
    let (h1, p1) = update_home_flag_on_nav_starting(nav_str_uri, true, 1);
    assert_eq!((h1, p1), (true, 0));
    let (h2, p2) = update_home_flag_on_nav_starting("about:blank#gorunum", h1, p1);
    assert_eq!((h2, p2), (true, 0));
    let (h3, p3) = update_home_flag_on_nav_starting("https://example.com/", h2, p2);
    assert_eq!((h3, p3), (false, 0));
    let (h4, p4) = update_home_flag_on_nav_starting("about:blank", h3, p3);
    assert_eq!((h4, p4), (false, 0));

    // Per-tab random bridge nonce injection and verification.
    let n1 = generate_home_bridge_nonce();
    let n2 = generate_home_bridge_nonce();
    assert_eq!(n1.len(), 32);
    assert_ne!(n1, n2);
    let html = "<!DOCTYPE html><html><header>x</header><head><title>T</title></head><body></body></html>";
    let injected = inject_home_bridge_nonce_script(html, &n1);
    assert!(injected.starts_with("<!DOCTYPE html>"));
    assert!(injected.contains("<head><script>"));
    assert!(injected.contains(&n1));
    assert!(!injected.contains("<header><script>"));
    let envelope = serde_json::json!({
        "__anvil_nonce": n1,
        "__anvil_payload": r#"{"type":"open_settings"}"#,
    })
    .to_string();
    assert_eq!(
        unwrap_verified_home_message(&envelope, Some(&n1)),
        Some(r#"{"type":"open_settings"}"#.to_string())
    );
    assert_eq!(unwrap_verified_home_message(&envelope, Some(&n2)), None);
    assert_eq!(unwrap_verified_home_message(&envelope, None), None);
    assert_eq!(
        unwrap_verified_home_message(r#"{"type":"open_settings"}"#, Some(&n1)),
        None
    );
    assert_eq!(
        unwrap_verified_home_message("not json", Some(&n1)),
        None
    );
}

#[cfg(windows)]
#[test]
fn webview_manager_sleep_uninitialized_tab_emits_tab_slept() {
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc;
    use std::sync::{Arc, RwLock};
    use crate::adblock_engine::AdblockService;
    use crate::config::AppPaths;
    use crate::ui::layout::Rect;

    let (tx, rx) = mpsc::channel();
    let mut mgr = WebViewManager::new(
        AppPaths::from_base(std::env::temp_dir().join("anvil_wv_unit")),
        false,
        Arc::new(RwLock::new(Arc::new(AdblockService::from_rules_for_test(&[])))),
        Arc::new(RwLock::new(Arc::new(std::collections::BTreeSet::new()))),
        Arc::new(AtomicBool::new(true)),
        tx,
        Arc::new(|| {}),
    );

    assert!(!mgr.is_ready());
    assert_eq!(mgr.browser_process_id(), None);

    mgr.create_or_wake_tab(
        0,
        42,
        "https://example.com".to_string(),
        Rect::new(0, 0, 800, 600),
        120.0,
        1.25,
        false,
    );
    mgr.prepare_and_sleep_tab(42, Some(PathBuf::from("unused.jpg")), false);
    match rx.try_recv().expect("expected TabSlept event") {
        WebViewEvent::TabSlept {
            tab_id,
            preview_path,
            scroll_y,
        } => {
            assert_eq!(tab_id, 42);
            assert_eq!(preview_path, None);
            assert_eq!(scroll_y, None);
        }
        other => panic!("unexpected event: {other:?}"),
    }

    // Private mode passes `None` preview path and still sleeps cleanly with zero disk capture.
    mgr.create_or_wake_tab(
        0,
        43,
        "https://example.org".to_string(),
        Rect::new(0, 0, 800, 600),
        0.0,
        1.0,
        false,
    );
    mgr.prepare_and_sleep_tab(43, None, true);
    assert!(matches!(
        rx.try_recv(),
        Ok(WebViewEvent::TabSlept {
            tab_id: 43,
            preview_path: None,
            scroll_y: None,
        })
    ));

    // Sleeping an unknown tab also completes cleanly without hanging.
    mgr.prepare_and_sleep_tab(999, Some(PathBuf::from("unused.jpg")), false);
    assert!(matches!(
        rx.try_recv(),
        Ok(WebViewEvent::TabSlept {
            tab_id: 999,
            scroll_y: None,
            ..
        })
    ));

    // Queueing anvil://home HTML, updating bounds via create_or_wake_tab must preserve pending_html!
    mgr.create_or_wake_tab(
        0,
        44,
        crate::config::HOME_PAGE_URL.to_string(),
        Rect::new(0, 0, 800, 600),
        0.0,
        1.0,
        true,
    );
    mgr.navigate_to_html(44, "<!DOCTYPE html><title>Home</title>");
    mgr.create_or_wake_tab(
        0,
        44,
        crate::config::HOME_PAGE_URL.to_string(),
        Rect::new(0, 0, 1024, 768),
        0.0,
        1.1,
        true,
    );
    assert_eq!(
        mgr.pending_tab_target(44),
        Some((
            crate::config::HOME_PAGE_URL,
            Some("<!DOCTYPE html><title>Home</title>")
        ))
    );
    mgr.navigate(44, "https://www.google.com/search?q=anvil");
    assert_eq!(
        mgr.pending_tab_target(44),
        Some(("https://www.google.com/search?q=anvil", None))
    );
    mgr.navigate(44, crate::config::HOME_PAGE_URL);
    assert_eq!(
        mgr.pending_tab_target(44),
        Some(("https://www.google.com/search?q=anvil", None))
    );
    mgr.navigate(44, crate::config::SETTINGS_PAGE_URL);
    assert_eq!(
        mgr.pending_tab_target(44),
        Some(("https://www.google.com/search?q=anvil", None))
    );
    mgr.close_tab(44);
    assert_eq!(mgr.pending_tab_target(44), None);

    // close_all and ClosePopup drain internal_queue and pending_popups safely without RefCell BorrowMutError!
    mgr.internal_queue
        .borrow_mut()
        .push_back(host::InternalMsg::ClosePopup(77));
    mgr.pending_popups.borrow_mut().insert(77, 0);
    mgr.poll_internal();
    assert!(!mgr.pending_popups.borrow().contains_key(&77));
    mgr.internal_queue
        .borrow_mut()
        .push_back(host::InternalMsg::ClosePopup(78));
    mgr.pending_popups.borrow_mut().insert(78, 0);
    mgr.close_all();
    assert!(mgr.internal_queue.borrow().is_empty());
    assert!(mgr.pending_popups.borrow().is_empty());

    // Autofill, default bg, permissions, and download dir state update cleanly even before controllers exist.
    assert_eq!(mgr.autofill_settings(), (true, true));
    mgr.apply_autofill_settings(false, true);
    assert_eq!(mgr.autofill_settings(), (false, true));
    mgr.set_default_background_color(12, 34, 56);
    assert_eq!(mgr.default_background_color(), (12, 34, 56, 255));
    assert_eq!(
        mgr.get_site_permission("https://example.com/app", "camera"),
        None
    );
    mgr.set_site_permission("https://EXAMPLE.COM/page", "CAMERA", Some(true));
    assert_eq!(
        mgr.get_site_permission("https://example.com", "camera"),
        Some(true)
    );
    mgr.set_site_permission("https://example.com", "camera", None);
    assert_eq!(
        mgr.get_site_permission("https://example.com", "camera"),
        None
    );
    mgr.clear_browsing_data(true, true, true);
    mgr.stop(999);
    mgr.reload_bypass_cache(999);
    mgr.set_tab_muted(999, true);
    mgr.print_tab(999);
    mgr.save_page_as(999);
    assert!(!mgr.pause_download(999));
    assert!(!mgr.resume_download(999));
    assert!(!mgr.cancel_download(999));
    assert!(!mgr.resolve_permission(999, PermissionDecision::Dismiss));
    assert!(PermissionDecision::AllowOnce.is_allow());
    assert!(!PermissionDecision::AllowOnce.should_remember());
    assert!(PermissionDecision::AllowAlways.is_allow());
    assert!(PermissionDecision::AllowAlways.should_remember());
    assert!(!PermissionDecision::DenyOnce.is_allow());
    assert!(!PermissionDecision::DenyOnce.should_remember());
    assert!(!PermissionDecision::DenyAlways.is_allow());
    assert!(PermissionDecision::DenyAlways.should_remember());
    assert!(!PermissionDecision::Dismiss.is_allow());
    assert!(!PermissionDecision::Dismiss.should_remember());
    mgr.sync_adblock_scripts();
    assert_eq!(mgr.current_download_dir(), None);
    let custom_dir = PathBuf::from(r"C:\Temp\AnvilDownloads");
    mgr.set_download_dir(Some(custom_dir.clone()));
    assert_eq!(mgr.current_download_dir(), Some(custom_dir));
    mgr.execute_script(999, "1+1");

    // Permission kind round-trip + legacy "clipboard" alias.
    for perm in [
        "camera",
        "microphone",
        "geolocation",
        "notifications",
        "clipboard_read",
        "autoplay",
        "local_fonts",
        "window_management",
        "file_read_write",
        "midi",
        "multiple_automatic_downloads",
        "other_sensors",
    ] {
        let kind = host::parse_permission_kind(perm)
            .unwrap_or_else(|| panic!("missing permission kind for {perm}"));
        assert_eq!(host::map_permission_kind(kind), perm);
    }
    assert_eq!(
        host::parse_permission_kind("clipboard").map(host::map_permission_kind),
        Some("clipboard_read")
    );
    assert_eq!(host::parse_permission_kind("unknown_kind"), None);
}

#[test]
fn sanitize_download_filename_blocks_traversal_reserved_names_and_caps_len() {
    assert_eq!(
        sanitize_download_filename(r"..\..\Windows\evil:file?.exe"),
        "evilfile.exe"
    );
    assert_eq!(sanitize_download_filename(".."), "download");
    assert_eq!(sanitize_download_filename("   ...  "), "download");
    assert_eq!(
        sanitize_download_filename("report_2026.pdf"),
        "report_2026.pdf"
    );
    assert_eq!(
        sanitize_download_filename("https://host/dir/arşiv.zip"),
        "arşiv.zip"
    );
    assert_eq!(sanitize_download_filename("CON"), "_CON");
    assert_eq!(sanitize_download_filename("con.txt"), "_con.txt");
    assert_eq!(sanitize_download_filename("LPT9.tar.gz"), "_LPT9.tar.gz");
    assert_eq!(sanitize_download_filename("nul"), "_nul");
    assert_eq!(sanitize_download_filename("COM1.bin"), "_COM1.bin");
    assert_eq!(sanitize_download_filename("console.txt"), "console.txt");

    let long_name = format!("{}.pdf", "a".repeat(220));
    let capped = sanitize_download_filename(&long_name);
    assert!(capped.chars().count() <= 180, "len={}", capped.chars().count());
    assert!(capped.ends_with(".pdf"));
}

#[test]
fn deduplicate_download_path_auto_numbers_collisions() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "anvil_dedup_dl_{}_{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");

    let p0 = deduplicate_download_path(&dir, "report.pdf");
    assert_eq!(p0, dir.join("report.pdf"));
    std::fs::write(&p0, b"0").expect("write p0");

    let p1 = deduplicate_download_path(&dir, "report.pdf");
    assert_eq!(p1, dir.join("report (1).pdf"));
    std::fs::write(&p1, b"1").expect("write p1");

    let p2 = deduplicate_download_path(&dir, "report.pdf");
    assert_eq!(p2, dir.join("report (2).pdf"));

    let reserved = deduplicate_download_path(&dir, "CON.txt");
    assert_eq!(reserved, dir.join("_CON.txt"));

    // Wave 2A [B7]: Avoid colliding with `.crdownload` siblings and reserved in-flight paths.
    let cr_target = dir.join("video.mp4.crdownload");
    std::fs::write(&cr_target, b"partial").expect("write crdownload");
    let p_cr = deduplicate_download_path_with_reserved(&dir, "video.mp4", &[]);
    assert_eq!(p_cr, dir.join("video (1).mp4"));

    let in_flight = vec![dir.join("video (1).mp4")];
    let p_res = deduplicate_download_path_with_reserved(&dir, "video.mp4", &in_flight);
    assert_eq!(p_res, dir.join("video (2).mp4"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn map_process_failed_kind_treats_unresponsive_non_destructively() {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
    };
    assert_eq!(
        host::map_process_failed_kind(COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE),
        ("unresponsive", false, false)
    );
    assert_eq!(
        host::map_process_failed_kind(COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED),
        ("renderer", false, true)
    );
    assert_eq!(
        host::map_process_failed_kind(COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED),
        ("browser", true, true)
    );
}

#[test]
fn is_allowed_external_protocol_enforces_strict_allowlist() {
    assert!(is_allowed_external_protocol("mailto:hello@example.com"));
    assert!(is_allowed_external_protocol("tel:+905551234567"));
    assert!(is_allowed_external_protocol("magnet:?xt=urn:btih:abcdef"));
    assert!(is_allowed_external_protocol("steam://run/440"));
    assert!(is_allowed_external_protocol("zoommtg://zoom.us/join?confno=123"));
    assert!(is_allowed_external_protocol("vscode://file/C:/repo/main.rs"));
    assert!(is_allowed_external_protocol("discord://-/invite/abc"));
    assert!(is_allowed_external_protocol("tg://resolve?domain=anvil"));

    assert!(!is_allowed_external_protocol("javascript:alert(1)"));
    assert!(!is_allowed_external_protocol("file:///C:/Windows/win.ini"));
    assert!(!is_allowed_external_protocol("cmd://whoami"));
    assert!(!is_allowed_external_protocol("powershell://-enc"));
    assert!(!is_allowed_external_protocol("ms-msdt:/id PCWDiagnostic"));
    assert!(!is_allowed_external_protocol("data:text/html,hi"));
    assert!(!is_allowed_external_protocol("https://example.com"));
    assert!(!is_allowed_external_protocol("http://example.com"));
    assert!(!is_allowed_external_protocol("steam:run/440"));
    assert!(!is_allowed_external_protocol("steam://"));
    assert!(!is_allowed_external_protocol("mailto:"));
    assert!(!is_allowed_external_protocol("mailto:a@b.com\nInjected"));
}

#[test]
fn format_popup_title_includes_origin_for_anti_phishing() {
    assert_eq!(
        format_popup_title("Sign in", "https://accounts.google.com/o/oauth2/auth"),
        "Sign in — https://accounts.google.com"
    );
    assert_eq!(
        format_popup_title("", "https://login.microsoftonline.com/common"),
        "https://login.microsoftonline.com"
    );
    assert_eq!(
        format_popup_title("Loading", "about:blank"),
        "Loading — about:blank"
    );
    assert_eq!(format_popup_title("", ""), "AnvilBrowser");
}

#[test]
fn build_early_adblock_doc_created_js_escapes_and_guards_domains() {
    let mut paused = BTreeSet::new();
    paused.insert("Example.COM.".to_string());
    let js = build_early_adblock_doc_created_js(
        Some(".ad </script> { display: none !important; }"),
        "window.__yt=1;",
        &["www.youtube.com"],
        &["accounts.google.com"],
        &paused,
    );
    assert!(js.contains("accounts.google.com"));
    assert!(js.contains("example.com"));
    assert!(js.contains("www.youtube.com"));
    assert!(js.contains("__anvil_cosmetic_early"));
    assert!(js.contains("MutationObserver"));
    assert!(!js.contains("</script>"));
}

#[test]
fn is_certificate_error_status_matches_webview2_cert_range() {
    for s in 1..=5 {
        assert!(is_certificate_error_status(s));
    }
    assert!(!is_certificate_error_status(0));
    assert!(!is_certificate_error_status(6));
    assert!(!is_certificate_error_status(14));
}

#[test]
fn about_blank_fragment_and_bidi_filename_and_find_count_parser() {
    assert!(is_about_blank_url(""));
    assert!(is_about_blank_url("about:blank"));
    assert!(is_about_blank_url("ABOUT:BLANK#gorunum"));
    assert!(!is_about_blank_url("https://about:blank"));
    assert!(!is_about_blank_url("about:srcdoc"));

    assert!(is_allowed_home_message_source(true, "about:blank#gorunum"));
    assert_eq!(
        update_home_flag_on_nav_starting("about:blank#gorunum", true, 0),
        (true, 0)
    );
    assert_eq!(
        update_home_flag_on_nav_starting("about:blank#gorunum", false, 0),
        (false, 0)
    );

    // BiDi override/isolate spoofing chars stripped cleanly.
    let bidi_spoof = "invoice\u{202E}fdp.exe\u{2066}\u{2069}\u{200E}\u{061C}.pdf";
    let clean = sanitize_download_filename(bidi_spoof);
    assert!(!clean.chars().any(|c| matches!(
        c,
        '\u{061C}' | '\u{200E}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )));
    assert_eq!(clean, "invoicefdp.exe.pdf");

    assert_eq!(
        percent_decode_utf8("rapor%20%C5%9Feker.pdf"),
        "rapor şeker.pdf"
    );

    assert_eq!(
        parse_find_match_count_json(r#"{"current":2,"total":14}"#),
        Some((2, 14))
    );
    assert_eq!(
        parse_find_match_count_json(r#""{\"current\":19,\"total\":5}""#),
        Some((5, 5))
    );
    assert_eq!(parse_find_match_count_json("null"), None);

    let js_step = build_find_count_js("anvil", false, false, false);
    assert!(js_step.contains("createTreeWalker"));
    assert!(js_step.contains("offsetParent===null"));
    assert!(js_step.contains("hasAttribute(\"hidden\")"));
    assert!(js_step.contains("maxNodes=15000"));
    assert!(!js_step.contains("getComputedStyle"));
    assert!(!js_step.contains("collapseToStart"));
    assert!(js_step.contains("toLowerCase()"));
    assert!(!js_step.contains("toLocaleLowerCase"));
    assert!(js_step.contains("if(!document.body)"));

    let js_inc = build_find_count_js("anvil", false, false, true);
    assert!(js_inc.contains("collapseToStart()"));
    assert!(!js_inc.contains("getComputedStyle"));
}

#[cfg(windows)]
#[test]
fn wave1_private_webview_manager_uses_isolated_temp_dir_and_cleans_up() {
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc;
    use std::sync::{Arc, RwLock};
    use crate::adblock_engine::AdblockService;
    use crate::config::AppPaths;

    let base = std::env::temp_dir().join(format!("anvil_wv_priv_base_{}", std::process::id()));
    let paths = AppPaths::from_base(base);
    let normal_profile = paths.webview_profile_dir();

    let (tx1, _rx1) = mpsc::channel();
    let mgr_normal = WebViewManager::new(
        paths.clone(),
        false,
        Arc::new(RwLock::new(Arc::new(AdblockService::from_rules_for_test(&[])))),
        Arc::new(RwLock::new(Arc::new(std::collections::BTreeSet::new()))),
        Arc::new(AtomicBool::new(true)),
        tx1,
        Arc::new(|| {}),
    );
    assert_eq!(mgr_normal.resolved_user_data_dir(), normal_profile);

    let (tx2, _rx2) = mpsc::channel();
    let mut mgr_private = WebViewManager::new(
        paths,
        true,
        Arc::new(RwLock::new(Arc::new(AdblockService::from_rules_for_test(&[])))),
        Arc::new(RwLock::new(Arc::new(std::collections::BTreeSet::new()))),
        Arc::new(AtomicBool::new(true)),
        tx2,
        Arc::new(|| {}),
    );
    let priv_dir = mgr_private.resolved_user_data_dir();
    assert_ne!(priv_dir, normal_profile);
    assert!(
        priv_dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("AnvilBrowser_Private_")),
        "unexpected private dir name: {priv_dir:?}"
    );
    std::fs::create_dir_all(&priv_dir).unwrap();
    std::fs::write(priv_dir.join("marker.tmp"), b"1").unwrap();
    assert!(priv_dir.exists());

    // Clear with completion flag when no tabs exist marks done immediately and returns false.
    let done = Arc::new(AtomicBool::new(false));
    let started = mgr_private.clear_browsing_data_with_completion(false, false, true, Some(Arc::clone(&done)));
    assert!(!started);
    assert!(done.load(std::sync::atomic::Ordering::Acquire));

    mgr_private.close_all();
    assert!(!priv_dir.exists(), "private temp dir should be removed on close_all");
}

#[test]
fn sleep_probe_parser_and_dirty_form_abort_rules_work() {
    let js = build_sleep_probe_js();
    assert!(js.contains("scrollY"));
    assert!(js.contains("formDirty"));
    assert!(js.contains("contenteditable"));
    assert!(js.contains("__anvilUserEdited"));
    assert!(js.contains("defaultValue"));
    assert!(js.contains("200"));
    let tracker = build_dirty_edit_tracker_doc_created_js();
    assert!(tracker.contains("__anvilUserEdited"));
    assert!(tracker.contains("isContentEditable"));

    assert_eq!(
        parse_sleep_probe_json(r#"{"scrollY":123.5,"formDirty":true}"#),
        (Some(123.5), true)
    );
    assert_eq!(
        parse_sleep_probe_json(r#""{\"scrollY\":42,\"formDirty\":false}""#),
        (Some(42.0), false)
    );
    assert_eq!(parse_sleep_probe_json("250"), (Some(250.0), false));
    assert_eq!(parse_sleep_probe_json("null"), (None, false));
    assert_eq!(parse_sleep_probe_json("{bad"), (None, false));

    assert!(should_abort_sleep_for_dirty_form(false, true));
    assert!(!should_abort_sleep_for_dirty_form(false, false));
    assert!(!should_abort_sleep_for_dirty_form(true, true));
    assert!(!should_abort_sleep_for_dirty_form(true, false));
}

#[test]
fn screenshot_filename_and_collision_dedup_work() {
    let name = format_screenshot_filename(2026, 4, 9, 8, 5, 3);
    assert_eq!(name, "AnvilBrowser-Screenshot-20260409-080503.png");

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "anvil_shot_dedup_{}_{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");

    let p1 = deduplicate_screenshot_path(&dir, &name);
    assert_eq!(p1, dir.join(&name));
    std::fs::write(&p1, b"1").expect("write p1");

    let p2 = deduplicate_screenshot_path(&dir, &name);
    assert_eq!(
        p2,
        dir.join("AnvilBrowser-Screenshot-20260409-080503-2.png")
    );
    std::fs::write(&p2, b"2").expect("write p2");

    let p3 = deduplicate_screenshot_path(&dir, &name);
    assert_eq!(
        p3,
        dir.join("AnvilBrowser-Screenshot-20260409-080503-3.png")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn write_screenshot_unique_avoids_overwrites_under_concurrent_rapid_saves() {
    let name = format_screenshot_filename(2026, 4, 9, 8, 5, 3);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "anvil_shot_unique_{}_{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");

    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let mut handles = Vec::new();
    for idx in 0..2u8 {
        let dir_c = dir.clone();
        let name_c = name.clone();
        let bar = std::sync::Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            let payload = format!("png-payload-{idx}").into_bytes();
            bar.wait();
            let saved = write_screenshot_unique(&dir_c, &name_c, &payload)
                .expect("atomic screenshot write succeeds");
            (saved, payload)
        }));
    }

    let (p1, b1) = handles.remove(0).join().expect("thread 1 ok");
    let (p2, b2) = handles.remove(0).join().expect("thread 2 ok");
    assert_ne!(p1, p2, "concurrent rapid saves must produce distinct paths");
    assert_eq!(std::fs::read(&p1).expect("read p1"), b1);
    assert_eq!(std::fs::read(&p2).expect("read p2"), b2);

    let p3 = write_screenshot_unique(&dir, &name, b"png-payload-2").expect("third save ok");
    assert_ne!(p3, p1);
    assert_ne!(p3, p2);
    assert_eq!(
        p3.file_name().and_then(|n| n.to_str()),
        Some("AnvilBrowser-Screenshot-20260409-080503-3.png")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn browser_process_exited_clears_pending_creating_and_emits_event_and_missing_screenshot_fails_cleanly() {
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc;
    use std::sync::{Arc, RwLock};
    use crate::adblock_engine::AdblockService;
    use crate::config::AppPaths;
    use crate::ui::layout::Rect;

    let (tx, rx) = mpsc::channel();
    let mut mgr = WebViewManager::new(
        AppPaths::from_base(std::env::temp_dir().join("anvil_wv_exit_test")),
        false,
        Arc::new(RwLock::new(Arc::new(AdblockService::from_rules_for_test(&[])))),
        Arc::new(RwLock::new(Arc::new(BTreeSet::new()))),
        Arc::new(AtomicBool::new(true)),
        tx,
        Arc::new(|| {}),
    );

    mgr.creating_tabs.insert(
        10,
        host::PendingTabRequest {
            gen: 1,
            parent_hwnd: 0,
            url: "https://example.com".to_string(),
            pending_html: None,
            bounds: Rect::new(0, 0, 800, 600),
            scroll_y: 0.0,
            zoom_factor: 1.0,
            visible: true,
            low_memory: false,
            muted: false,
            cancelled: false,
        },
    );
    mgr.pending_tabs.insert(
        11,
        host::PendingTabRequest {
            gen: 2,
            parent_hwnd: 0,
            url: "https://example.org".to_string(),
            pending_html: None,
            bounds: Rect::new(0, 0, 800, 600),
            scroll_y: 0.0,
            zoom_factor: 1.0,
            visible: true,
            low_memory: false,
            muted: false,
            cancelled: false,
        },
    );
    mgr.internal_queue
        .borrow_mut()
        .push_back(host::InternalMsg::ClosePopup(99));

    mgr.reset_state_on_browser_process_exit();
    assert!(mgr.creating_tabs.is_empty());
    assert!(mgr.pending_tabs.is_empty());
    assert!(mgr.internal_queue.borrow().is_empty());

    let mut saw_exit = false;
    while let Ok(ev) = rx.try_recv() {
        if matches!(ev, WebViewEvent::BrowserProcessExited) {
            saw_exit = true;
        }
    }
    assert!(saw_exit, "expected WebViewEvent::BrowserProcessExited");

    // Capturing screenshot on an unmounted tab emits a clean failure event.
    mgr.capture_screenshot_png(
        999,
        PathBuf::from("C:\\Temp"),
        "nope.png".to_string(),
    );
    let ev = rx.try_recv().expect("expected ScreenshotCaptured event");
    assert!(matches!(
        ev,
        WebViewEvent::ScreenshotCaptured {
            tab_id: 999,
            ok: false,
            error: Some(_),
            preview_rgba: None,
            ..
        }
    ));
}

#[test]
fn build_screenshot_preview_rgba_decodes_resizes_premultiplies_and_rejects_corrupt_input() {
    // Large 1120x800 PNG (7:5) fits within 560x320 -> exact 448x320 preserving aspect ratio.
    let large_png = make_synthetic_png(1120, 800);
    let (w, h, rgba) = build_screenshot_preview_rgba(&large_png, 560, 320)
        .expect("large PNG should produce preview RGBA");
    assert_eq!((w, h), (448, 320));
    assert_eq!(rgba.len(), (w * h * 4) as usize);

    // Small 200x100 PNG with semi-transparent pixel is kept unscaled and premultiplied.
    let mut small = RgbaImage::from_pixel(200, 100, Rgba([200, 100, 50, 128]));
    small.put_pixel(0, 0, Rgba([255, 80, 40, 0]));
    let mut small_png = Vec::new();
    small
        .write_to(&mut Cursor::new(&mut small_png), ImageFormat::Png)
        .expect("encode small PNG");
    let (sw, sh, srgba) = build_screenshot_preview_rgba(&small_png, 560, 320)
        .expect("small PNG should decode");
    assert_eq!((sw, sh), (200, 100));
    assert_eq!(srgba.len(), (200 * 100 * 4) as usize);
    // Fully transparent pixel zeroes RGB under premultiplication.
    assert_eq!(&srgba[0..4], &[0, 0, 0, 0]);
    // Semi-transparent pixel premultiplies RGB by 128/255.
    assert_eq!(&srgba[4..8], &[100, 50, 25, 128]);

    // Corrupt, empty, and zero-bound inputs return None cleanly.
    assert!(build_screenshot_preview_rgba(b"", 560, 320).is_none());
    assert!(build_screenshot_preview_rgba(b"not a png", 560, 320).is_none());
    assert!(build_screenshot_preview_rgba(&small_png, 0, 320).is_none());
    assert!(build_screenshot_preview_rgba(&small_png, 560, 0).is_none());
}

#[cfg(windows)]
#[test]
fn clamp_popup_rect_handles_small_320x240_work_area_without_panicking() {
    use windows::Win32::Foundation::RECT;
    let small_work = RECT {
        left: 0,
        top: 0,
        right: 320,
        bottom: 240,
    };
    let features = popups::PopupFeatures {
        has_features: true,
        x: 500,
        y: 400,
        w: 520,
        h: 680,
    };
    let (x, y, w, h) = popups::clamp_popup_rect_for_work_area(small_work, features);
    assert_eq!((x, y, w, h), (0, 0, 320, 240));
}

#[cfg(windows)]
#[test]
fn v0103_gpu_acceleration_env_option_candidates_and_version_normalization() {
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc;
    use std::sync::{Arc, RwLock};

    use crate::adblock_engine::AdblockService;
    use crate::config::{AppPaths, GpuAccelerationMode, Settings};
    use super::host::{
        build_env_option_candidates, next_env_init_attempt_idx, normalize_target_browser_version,
        InternalMsg, HRESULT_ERROR_FILE_NOT_FOUND, HRESULT_ERROR_INVALID_STATE,
        HRESULT_E_INVALIDARG,
    };

    // Every GPU mode's candidates start with itself, contain all 3 unique modes, end with None,
    // and never disable the GPU sandbox or alter User-Agent.
    for preferred in GpuAccelerationMode::ALL {
        let cands = build_env_option_candidates(preferred);
        assert_eq!(cands.len(), 4);
        assert_eq!(cands[0], Some(preferred.webview_browser_args()));
        assert_eq!(cands[3], None);
        for args in cands.iter().flatten() {
            assert!(!args.contains("disable-gpu-sandbox"));
            assert!(!args.contains("user-agent"));
        }
    }
    assert!(GpuAccelerationMode::Auto
        .webview_browser_args()
        .contains("--ignore-gpu-blocklist"));
    assert!(GpuAccelerationMode::Auto
        .webview_browser_args()
        .contains("--enable-webgl"));
    assert!(GpuAccelerationMode::Auto
        .webview_browser_args()
        .contains("--enable-unsafe-swiftshader"));
    assert!(!GpuAccelerationMode::Hardware
        .webview_browser_args()
        .contains("swiftshader"));
    assert!(GpuAccelerationMode::Software
        .webview_browser_args()
        .contains("--disable-gpu"));

    // Runtime version normalization accepts 4-part u32 versions (with optional channel suffix)
    // and rejects truncated, extra-component, signed, or overflowing values.
    assert_eq!(
        normalize_target_browser_version("145.0.3800.47"),
        "145.0.3800.47"
    );
    assert_eq!(
        normalize_target_browser_version("136.0.3240.92 beta"),
        "136.0.3240.92"
    );
    assert_eq!(
        normalize_target_browser_version("145.0.3800.47 dev"),
        "145.0.3800.47"
    );
    assert_eq!(
        normalize_target_browser_version("145.0.3800.47 canary"),
        "145.0.3800.47"
    );
    for invalid in [
        "",
        "not-a-version",
        "145",
        "145.0",
        "1.2.3.4.5",
        "145.0..1",
        "+1.2.3.4",
        "99999999999999999999.0.0.0",
    ] {
        assert_eq!(
            normalize_target_browser_version(invalid),
            "",
            "must reject invalid runtime version: {invalid:?}"
        );
    }

    // Retryability & jump logic for ERROR_INVALID_STATE, ERROR_FILE_NOT_FOUND, and E_INVALIDARG.
    let cands = build_env_option_candidates(GpuAccelerationMode::Auto);
    assert_eq!(
        next_env_init_attempt_idx(&cands, 0, HRESULT_ERROR_INVALID_STATE),
        Some(1)
    );
    assert_eq!(
        next_env_init_attempt_idx(&cands, 2, HRESULT_ERROR_INVALID_STATE),
        Some(3)
    );
    assert_eq!(
        next_env_init_attempt_idx(&cands, 3, HRESULT_ERROR_INVALID_STATE),
        None
    );
    // ERROR_FILE_NOT_FOUND / E_INVALIDARG jump straight to the `None` fallback at index 3.
    assert_eq!(
        next_env_init_attempt_idx(&cands, 0, HRESULT_ERROR_FILE_NOT_FOUND),
        Some(3)
    );
    assert_eq!(
        next_env_init_attempt_idx(&cands, 0, HRESULT_E_INVALIDARG),
        Some(3)
    );
    assert_eq!(
        next_env_init_attempt_idx(&cands, 3, HRESULT_ERROR_FILE_NOT_FOUND),
        None
    );
    assert_eq!(
        next_env_init_attempt_idx(&cands, 3, HRESULT_E_INVALIDARG),
        None
    );
    assert_eq!(
        next_env_init_attempt_idx(&cands, 0, 0x8000_4005u32 as i32),
        None
    );

    // poll_internal ignores stale env_init_gen callbacks and emits EnvironmentFailed on fatal Err.
    let (tx, rx) = mpsc::channel();
    let mut mgr = WebViewManager::new(
        AppPaths::from_base(std::env::temp_dir().join("anvil_v0103_env_gen_test")),
        false,
        Arc::new(RwLock::new(Arc::new(AdblockService::from_rules_for_test(&[])))),
        Arc::new(RwLock::new(Arc::new(BTreeSet::new()))),
        Arc::new(AtomicBool::new(true)),
        tx,
        Arc::new(|| {}),
    );
    mgr.env_init_gen = 5;
    mgr.env_initializing = true;
    mgr.internal_queue.borrow_mut().push_back(InternalMsg::EnvCreated {
        gen: 4,
        attempt_idx: 0,
        result: Err((Some(0x8000_4005u32 as i32), "stale error".to_string())),
    });
    mgr.poll_internal();
    assert!(mgr.env_initializing, "stale gen callback must be ignored");
    assert!(rx.try_recv().is_err());

    mgr.internal_queue.borrow_mut().push_back(InternalMsg::EnvCreated {
        gen: 5,
        attempt_idx: 0,
        result: Err((Some(0x8000_4005u32 as i32), "fatal env error".to_string())),
    });
    mgr.poll_internal();
    assert!(!mgr.env_initializing);
    assert!(matches!(
        rx.try_recv(),
        Ok(WebViewEvent::EnvironmentFailed(msg)) if msg == "fatal env error"
    ));

    // Settings serde backward compatibility + roundtrip.
    let legacy: Settings = serde_json::from_str("{}").expect("legacy empty settings");
    assert_eq!(legacy.gpu_acceleration, GpuAccelerationMode::Auto);
    let custom = Settings {
        gpu_acceleration: GpuAccelerationMode::Software,
        ..Default::default()
    };
    let json = serde_json::to_string(&custom).expect("serialize settings");
    assert!(json.contains(r#""gpu_acceleration":"software""#));
    let roundtrip: Settings = serde_json::from_str(&json).expect("deserialize settings");
    assert_eq!(roundtrip.gpu_acceleration, GpuAccelerationMode::Software);
}

#[cfg(windows)]
#[test]
fn v0104_webview_manager_window_minimized_ignores_empty_bounds_and_toggles_cleanly() {
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc;
    use std::sync::{Arc, RwLock};

    use crate::adblock_engine::AdblockService;
    use crate::config::AppPaths;
    use crate::ui::layout::Rect;

    let (tx, _rx) = mpsc::channel();
    let mut mgr = WebViewManager::new(
        AppPaths::from_base(std::env::temp_dir().join("anvil_v0104_min_test")),
        false,
        Arc::new(RwLock::new(Arc::new(AdblockService::from_rules_for_test(&[])))),
        Arc::new(RwLock::new(Arc::new(BTreeSet::new()))),
        Arc::new(AtomicBool::new(true)),
        tx,
        Arc::new(|| {}),
    );
    let initial_bounds = Rect::new(48, 44, 1200, 760);
    mgr.create_or_wake_tab(
        1,
        10,
        "https://example.com".to_string(),
        initial_bounds,
        0.0,
        1.0,
        false,
    );
    assert_eq!(mgr.pending_tabs.get(&10).unwrap().bounds, initial_bounds);

    // Empty (0, 0) bounds from a minimized window must NEVER overwrite valid bounds.
    mgr.set_tab_bounds(10, Rect::new(0, 0, 0, 0));
    assert_eq!(mgr.pending_tabs.get(&10).unwrap().bounds, initial_bounds);
    mgr.create_or_wake_tab(
        1,
        10,
        "https://example.com".to_string(),
        Rect::new(0, 0, 0, 0),
        0.0,
        1.0,
        false,
    );
    assert_eq!(mgr.pending_tabs.get(&10).unwrap().bounds, initial_bounds);
    assert!(mgr.is_tab_mounted(10));
    assert!(!mgr.is_tab_mounted(999));

    // Corner region state distinguishes Unknown from Unclipped so restore into r == 0 clears stale HRGN.
    use super::host::{desired_tab_corner_rgn_state, TabCornerRgnState};
    assert_eq!(
        desired_tab_corner_rgn_state(1920, 1040, 0),
        TabCornerRgnState::Unclipped
    );
    assert_ne!(TabCornerRgnState::Unknown, TabCornerRgnState::Unclipped);
    assert_eq!(
        desired_tab_corner_rgn_state(1200, 760, 12),
        TabCornerRgnState::Rounded(1200, 760, 12)
    );

    // Minimizing and restoring flips window_minimized idempotently without dropping pending tabs.
    assert!(!mgr.window_minimized);
    mgr.set_window_minimized(true);
    assert!(mgr.window_minimized);
    mgr.set_window_minimized(true);
    assert!(mgr.window_minimized);
    mgr.focus_tab(10); // no-op while minimized
    mgr.notify_parent_window_position_changed(); // no-op while minimized
    mgr.set_window_minimized(false);
    assert!(!mgr.window_minimized);
    assert_eq!(mgr.pending_tabs.get(&10).unwrap().bounds, initial_bounds);
}

#[cfg(windows)]
#[test]
#[ignore = "requires live WebView2 Runtime outside sandbox"]
fn live_webview2_internal_bridge_home_and_settings() {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc;
    use std::sync::{Arc, RwLock};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use webview2_com::ExecuteScriptCompletedHandler;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW,
        RegisterClassW, TranslateMessage, CW_USEDEFAULT, MSG, PM_REMOVE, WINDOW_EX_STYLE,
        WNDCLASSW, WS_OVERLAPPEDWINDOW,
    };
    use windows_core::{w, HSTRING};

    use crate::adblock_engine::AdblockService;
    use crate::config::{AppPaths, Settings};
    use crate::home_page::{self, HomeBookmarkCard, HomeTopSite};
    use crate::internal_pages::{self, SettingsPageData, UpdateBannerState, WorkspaceSummary};
    use crate::theme::{theme_by_id, ThemeId};
    use crate::ui::layout::Rect;

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    fn pump(mgr: &mut WebViewManager, ms: u64) {
        let deadline = Instant::now() + Duration::from_millis(ms);
        let mut msg = MSG::default();
        while Instant::now() < deadline {
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            mgr.poll_internal();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn wait_for_nav_done(
        mgr: &mut WebViewManager,
        rx: &mpsc::Receiver<WebViewEvent>,
        target_tab: TabId,
        events: &mut Vec<WebViewEvent>,
        timeout_ms: u64,
    ) -> bool {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let mut msg = MSG::default();
        while Instant::now() < deadline {
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            mgr.poll_internal();
            while let Ok(ev) = rx.try_recv() {
                eprintln!("[DIAG Event] {:?}", ev);
                let done = matches!(
                    ev,
                    WebViewEvent::NavigationCompleted { tab_id, .. } if tab_id == target_tab
                );
                events.push(ev);
                if done {
                    return true;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    fn drain_events(
        mgr: &mut WebViewManager,
        rx: &mpsc::Receiver<WebViewEvent>,
        events: &mut Vec<WebViewEvent>,
        ms: u64,
    ) {
        let deadline = Instant::now() + Duration::from_millis(ms);
        let mut msg = MSG::default();
        while Instant::now() < deadline {
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            mgr.poll_internal();
            while let Ok(ev) = rx.try_recv() {
                eprintln!("[DIAG Event] {:?}", ev);
                events.push(ev);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn eval_js(mgr: &mut WebViewManager, tab_id: TabId, script: &str) -> String {
        let result = Rc::new(RefCell::new(None::<String>));
        let res_cb = Rc::clone(&result);
        let wv = mgr
            .tabs
            .get(&tab_id)
            .expect("tab must be live")
            .webview
            .clone();
        let handler = ExecuteScriptCompletedHandler::create(Box::new(move |hr, json| {
            *res_cb.borrow_mut() = Some(format!("hr={hr:?} val={json}"));
            Ok(())
        }));
        let wide = HSTRING::from(script);
        unsafe {
            wv.ExecuteScript(&wide, &handler).expect("ExecuteScript");
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut msg = MSG::default();
        while Instant::now() < deadline {
            if let Some(val) = result.borrow().clone() {
                return val;
            }
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            mgr.poll_internal();
            std::thread::sleep(Duration::from_millis(10));
        }
        "TIMEOUT".to_string()
    }

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let hinst = unsafe { GetModuleHandleW(None) }.expect("module handle");
    let cls_name = w!("AnvilLiveBridgeTestWnd");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd_proc),
        hInstance: hinst.into(),
        lpszClassName: cls_name,
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassW(&wc);
    }
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            cls_name,
            w!("AnvilLiveBridgeTest"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1024,
            768,
            None,
            None,
            Some(hinst.into()),
            None,
        )
    }
    .expect("CreateWindowExW");

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let temp_dir = std::env::temp_dir().join(format!(
        "anvil_live_bridge_{}_{nanos}",
        std::process::id()
    ));
    let paths = AppPaths::from_base(temp_dir.clone());

    let (tx, rx) = mpsc::channel();
    let mut mgr = WebViewManager::new(
        paths.clone(),
        false,
        Arc::new(RwLock::new(Arc::new(AdblockService::from_rules_for_test(&[])))),
        Arc::new(RwLock::new(Arc::new(BTreeSet::new()))),
        Arc::new(AtomicBool::new(true)),
        tx,
        Arc::new(|| {}),
    );
    mgr.init_environment().expect("init_environment");

    let mut events = Vec::new();
    let env_deadline = Instant::now() + Duration::from_secs(15);
    while !mgr.is_ready() && Instant::now() < env_deadline {
        pump(&mut mgr, 25);
        while let Ok(ev) = rx.try_recv() {
            eprintln!("[DIAG Event] {:?}", ev);
            events.push(ev);
        }
    }
    assert!(mgr.is_ready(), "WebView2 environment failed to initialize");

    // --- TEST 1: anvil://home ---
    let theme = theme_by_id(ThemeId::SunsetGlass);
    let bookmarks = vec![HomeBookmarkCard {
        url: "https://example.com/".to_string(),
        title: "Example".to_string(),
        domain: "example.com".to_string(),
        group_name: "Genel".to_string(),
        favicon_data_uri: None,
    }];
    let top_sites = vec![HomeTopSite {
        title: "Rust".to_string(),
        url: "https://www.rust-lang.org/".to_string(),
        favicon_data_uri: None,
    }];
    let home_html = home_page::render_home_html_with_top_sites(
        theme,
        "Google",
        &bookmarks,
        &["Genel".to_string()],
        &top_sites,
        false,
    );

    mgr.create_or_wake_tab(
        hwnd.0 as isize,
        1,
        crate::config::HOME_PAGE_URL.to_string(),
        Rect::new(0, 0, 1024, 768),
        0.0,
        1.0,
        true,
    );
    mgr.navigate_to_html(1, &home_html);
    let nav_ok = wait_for_nav_done(&mut mgr, &rx, 1, &mut events, 15_000);
    eprintln!("[DIAG] home nav_ok={nav_ok}");
    assert!(nav_ok, "home navigation did not complete");

    let probe = eval_js(
        &mut mgr,
        1,
        r#"(function(){
            return JSON.stringify({
                href: location.href,
                origin: location.origin,
                hasChrome: typeof window.chrome,
                hasWebview: typeof (window.chrome && window.chrome.webview),
                hasPostMessage: typeof (window.chrome && window.chrome.webview && window.chrome.webview.postMessage),
                hasSettingsBtn: !!document.getElementById('settingsBtn'),
                hasTopTile: !!document.querySelector('.top-tile'),
                hasCardLink: !!document.querySelector('.card-link')
            });
        })()"#,
    );
    eprintln!("[DIAG home probe] {probe}");

    events.clear();
    let click_home = eval_js(
        &mut mgr,
        1,
        r#"(function(){
            try {
                document.getElementById('settingsBtn').click();
                document.querySelector('.top-tile').click();
                document.querySelector('.card-link').click();
                document.querySelector('.top-tile-rm').click();
                document.querySelector('[data-act="remove"]').click();
                return 'clicked_ok';
            } catch (e) {
                return 'err:' + String(e);
            }
        })()"#,
    );
    eprintln!("[DIAG home click] {click_home}");
    drain_events(&mut mgr, &rx, &mut events, 1000);

    let home_msgs: Vec<String> = events
        .iter()
        .filter_map(|ev| match ev {
            WebViewEvent::WebMessage(1, s) => Some(s.clone()),
            _ => None,
        })
        .collect();
    eprintln!("[DIAG home web_messages] {:?}", home_msgs);

    // --- TEST 2: anvil://settings ---
    let settings = Settings::default();
    let workspaces = vec![WorkspaceSummary {
        id: 1,
        name: "Genel".to_string(),
        badge: "GN".to_string(),
        tab_count: 1,
    }];
    let settings_html = internal_pages::render_settings_html(&SettingsPageData {
        theme,
        settings: &settings,
        workspaces: &workspaces,
        site_permissions: &[],
        adblock_refresh_status: None,
        adblock_refreshing: false,
        update: UpdateBannerState::default(),
        is_private: false,
        chrome_all_importing: false,
        chrome_profiles_loading: false,
        chrome_profiles: &[],
        is_default_browser: false,
        status_message: None,
    });
    mgr.create_or_wake_tab(
        hwnd.0 as isize,
        2,
        crate::config::SETTINGS_PAGE_URL.to_string(),
        Rect::new(0, 0, 1024, 768),
        0.0,
        1.0,
        true,
    );
    // Trigger rapid double navigate_to_html to verify pending_home_loads counter handles it.
    mgr.navigate_to_html(2, &settings_html);
    mgr.navigate_to_html(2, &settings_html);
    let nav2_ok = wait_for_nav_done(&mut mgr, &rx, 2, &mut events, 15_000);
    eprintln!("[DIAG] settings nav_ok={nav2_ok}");
    assert!(nav2_ok, "settings navigation did not complete");

    let probe2 = eval_js(
        &mut mgr,
        2,
        r#"(function(){
            return JSON.stringify({
                href: location.href,
                origin: location.origin,
                hasThemeBtn: !!document.querySelector('[data-theme="swiss-nocturne"]'),
                hasToggleBtn: !!document.querySelector('[data-toggle="show_ram_pill"]')
            });
        })()"#,
    );
    eprintln!("[DIAG settings probe] {probe2}");

    events.clear();
    let click_settings = eval_js(
        &mut mgr,
        2,
        r#"(function(){
            try {
                document.querySelector('[data-theme="swiss-nocturne"]').click();
                document.querySelector('[data-toggle="show_ram_pill"]').click();
                return 'clicked_ok';
            } catch (e) {
                return 'err:' + String(e);
            }
        })()"#,
    );
    eprintln!("[DIAG settings click] {click_settings}");
    drain_events(&mut mgr, &rx, &mut events, 1000);

    let settings_msgs: Vec<String> = events
        .iter()
        .filter_map(|ev| match ev {
            WebViewEvent::WebMessage(2, s) => Some(s.clone()),
            _ => None,
        })
        .collect();
    eprintln!("[DIAG settings web_messages] {:?}", settings_msgs);

    // --- TEST 3: Unarmed data: navigation spoof attempt ---
    mgr.create_or_wake_tab(
        hwnd.0 as isize,
        3,
        "data:text/html,<script>setTimeout(()=>window.chrome.webview.postMessage('{\"type\":\"open_settings\"}'),100)</script>".to_string(),
        Rect::new(0, 0, 1024, 768),
        0.0,
        1.0,
        true,
    );
    events.clear();
    let nav3_ok = wait_for_nav_done(&mut mgr, &rx, 3, &mut events, 15_000);
    eprintln!("[DIAG] spoof nav_ok={nav3_ok}");
    drain_events(&mut mgr, &rx, &mut events, 800);
    let spoof_msgs: Vec<String> = events
        .iter()
        .filter_map(|ev| match ev {
            WebViewEvent::WebMessage(3, s) => Some(s.clone()),
            _ => None,
        })
        .collect();
    eprintln!("[DIAG spoof web_messages] {:?}", spoof_msgs);

    // --- TEST 4: Base64 data: spoof navigating away from armed internal tab ---
    // base64("<script>setTimeout(()=>window.chrome.webview.postMessage('{\"type\":\"open_settings\"}'),100)</script>")
    mgr.navigate(
        1,
        "data:text/html;charset=utf-8;base64,PHNjcmlwdD5zZXRUaW1lb3V0KCgpPT53aW5kb3cuY2hyb21lLndlYnZpZXcucG9zdE1lc3NhZ2UoJ3sidHlwZSI6Im9wZW5fc2V0dGluZ3MifScpLDEwMCk8L3NjcmlwdD4=",
    );
    events.clear();
    let nav4_ok = wait_for_nav_done(&mut mgr, &rx, 1, &mut events, 15_000);
    eprintln!("[DIAG] b64 spoof nav_ok={nav4_ok}");
    drain_events(&mut mgr, &rx, &mut events, 800);
    let b64_spoof_msgs: Vec<String> = events
        .iter()
        .filter_map(|ev| match ev {
            WebViewEvent::WebMessage(1, s) => Some(s.clone()),
            _ => None,
        })
        .collect();
    eprintln!("[DIAG b64 spoof web_messages] {:?}", b64_spoof_msgs);

    // --- TEST 5: Simulated renderer race — direct webview.Navigate to base64 data: while armed ---
    // Even if pending_home_loads > 0, the per-tab random bridge nonce blocks any spoof message.
    if let Some(tab) = mgr.tabs.get(&2) {
        tab.is_home_page.set(true);
        tab.pending_home_loads.set(1);
        *tab.home_bridge_nonce.borrow_mut() = Some(generate_home_bridge_nonce());
        let wv = tab.webview.clone();
        let spoof_uri = HSTRING::from(
            "data:text/html;charset=utf-8;base64,PHNjcmlwdD5zZXRUaW1lb3V0KCgpPT53aW5kb3cuY2hyb21lLndlYnZpZXcucG9zdE1lc3NhZ2UoJ3sidHlwZSI6Im9wZW5fc2V0dGluZ3MifScpLDEwMCk8L3NjcmlwdD4=",
        );
        unsafe {
            let _ = wv.Navigate(&spoof_uri);
        }
    }
    events.clear();
    let nav5_ok = wait_for_nav_done(&mut mgr, &rx, 2, &mut events, 15_000);
    eprintln!("[DIAG] race spoof nav_ok={nav5_ok}");
    drain_events(&mut mgr, &rx, &mut events, 800);
    let race_spoof_msgs: Vec<String> = events
        .iter()
        .filter_map(|ev| match ev {
            WebViewEvent::WebMessage(2, s) => Some(s.clone()),
            _ => None,
        })
        .collect();
    eprintln!("[DIAG race spoof web_messages] {:?}", race_spoof_msgs);

    // --- TEST 6: Live WebGL 2 context & Desktop UA verification ---
    let webgl_probe = eval_js(
        &mut mgr,
        3,
        r#"(() => {
            const c = document.createElement('canvas');
            const gl = c.getContext('webgl2');
            if (!gl) return JSON.stringify({ ok: false, ua: navigator.userAgent });
            const dbg = gl.getExtension('WEBGL_debug_renderer_info');
            return JSON.stringify({
                ok: true,
                version: gl.getParameter(gl.VERSION),
                vendor: dbg ? gl.getParameter(dbg.UNMASKED_VENDOR_WEBGL) : gl.getParameter(gl.VENDOR),
                renderer: dbg ? gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL) : gl.getParameter(gl.RENDERER),
                ua: navigator.userAgent
            });
        })()"#,
    );
    eprintln!("[DIAG WebGL2 probe] {webgl_probe}");

    // --- TEST 6b: Rapid minimize/restore WebView2 compositor & JS responsiveness ---
    for _ in 0..3 {
        mgr.set_window_minimized(true);
        mgr.set_tab_bounds(3, Rect::new(0, 0, 0, 0)); // must be ignored
        pump(&mut mgr, 60);
        mgr.set_tab_bounds(3, Rect::new(0, 0, 1024, 768));
        mgr.set_window_minimized(false);
        mgr.notify_parent_window_position_changed();
        pump(&mut mgr, 80);
    }
    let post_restore_probe = eval_js(
        &mut mgr,
        3,
        r#"(() => {
            const c = document.createElement('canvas');
            const gl = c.getContext('webgl2');
            return JSON.stringify({ alive: 1 + 1 === 2, webgl2: Boolean(gl) });
        })()"#,
    );
    eprintln!("[DIAG Post-restore probe] {post_restore_probe}");

    // --- TEST 7: Second WebViewManager sharing the same UserDataFolder with a different GPU mode ---
    // Must transparently recover from ERROR_INVALID_STATE (0x8007139F) and initialize cleanly.
    let (tx2, rx2) = mpsc::channel();
    let mut mgr2 = WebViewManager::new(
        paths,
        false,
        Arc::new(RwLock::new(Arc::new(AdblockService::from_rules_for_test(&[])))),
        Arc::new(RwLock::new(Arc::new(BTreeSet::new()))),
        Arc::new(AtomicBool::new(true)),
        tx2,
        Arc::new(|| {}),
    );
    mgr2.set_gpu_acceleration(crate::config::GpuAccelerationMode::Software);
    mgr2.init_environment().expect("mgr2 init_environment");
    let mgr2_deadline = Instant::now() + Duration::from_secs(15);
    while !mgr2.is_ready() && Instant::now() < mgr2_deadline {
        pump(&mut mgr, 15);
        pump(&mut mgr2, 15);
        while let Ok(ev) = rx2.try_recv() {
            eprintln!("[DIAG mgr2 Event] {:?}", ev);
        }
    }
    let mgr2_ready = mgr2.is_ready();
    mgr2.close_all();

    mgr.close_all();
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
    let _ = std::fs::remove_dir_all(&temp_dir);

    assert!(
        webgl_probe.contains(r#"\"ok\":true"#) && webgl_probe.contains("WebGL 2.0"),
        "WebGL 2 context must be available in live WebView2, got: {webgl_probe}"
    );
    assert!(
        post_restore_probe.contains(r#"\"alive\":true"#)
            && post_restore_probe.contains(r#"\"webgl2\":true"#),
        "WebView2 must remain responsive with WebGL 2 after minimize/restore cycles, got: {post_restore_probe}"
    );
    assert!(
        webgl_probe.contains("Edg/"),
        "Desktop Edge WebView2 User-Agent must remain intact, got: {webgl_probe}"
    );
    assert!(
        mgr2_ready,
        "Second WebViewManager with mismatched GPU mode on same UserDataFolder must recover via fallback"
    );

    assert!(
        home_msgs.iter().any(|m| m.contains("open_settings")),
        "expected open_settings from home, got {home_msgs:?}"
    );
    assert!(
        home_msgs.iter().any(|m| m.contains("rust-lang.org")),
        "expected top-tile navigate from home, got {home_msgs:?}"
    );
    assert!(
        home_msgs.iter().any(|m| m.contains("example.com")),
        "expected card-link navigate from home, got {home_msgs:?}"
    );
    assert!(
        home_msgs.iter().any(|m| m.contains("remove_top_site")),
        "expected remove_top_site from home, got {home_msgs:?}"
    );
    assert!(
        home_msgs.iter().any(|m| m.contains("remove_bookmark")),
        "expected remove_bookmark from home, got {home_msgs:?}"
    );
    assert!(
        settings_msgs.iter().any(|m| m.contains("set_theme")),
        "expected set_theme from settings, got {settings_msgs:?}"
    );
    assert!(
        settings_msgs.iter().any(|m| m.contains("set_toggle")),
        "expected set_toggle from settings, got {settings_msgs:?}"
    );
    assert!(
        spoof_msgs.is_empty(),
        "unarmed data: page must NOT deliver WebMessage, got {spoof_msgs:?}"
    );
    assert!(
        b64_spoof_msgs.is_empty(),
        "base64 data: spoof page must NOT deliver WebMessage, got {b64_spoof_msgs:?}"
    );
    assert!(
        race_spoof_msgs.is_empty(),
        "race base64 data: spoof page must NOT deliver WebMessage, got {race_spoof_msgs:?}"
    );
}
