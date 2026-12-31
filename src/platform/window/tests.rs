use std::collections::BTreeSet;

use super::*;
use crate::session::{NavHistory, SplitPane, SplitState};
use crate::ui::layout::Rect;

const VK_A: u16 = 0x41;
const VK_C: u16 = 0x43;
const VK_V: u16 = 0x56;
const VK_X: u16 = 0x58;
const VK_Z: u16 = 0x5A;

#[test]
fn shortcut_to_action_maps_all_spec_and_navigation_shortcuts() {
    assert_eq!(
        shortcut_to_action(VK_T, true, false, false),
        Some(BrowserAction::NewTab)
    );
    assert_eq!(
        shortcut_to_action(VK_W, true, false, false),
        Some(BrowserAction::CloseTab)
    );
    assert_eq!(
        shortcut_to_action(VK_T, true, true, false),
        Some(BrowserAction::ReopenClosedTab)
    );
    assert_eq!(
        shortcut_to_action(VK_TAB, true, false, false),
        Some(BrowserAction::NextTab)
    );
    assert_eq!(
        shortcut_to_action(VK_TAB, true, true, false),
        Some(BrowserAction::PrevTab)
    );
    for digit in 0..9u16 {
        assert_eq!(
            shortcut_to_action(VK_1 + digit, true, false, false),
            Some(BrowserAction::JumpToTab(digit as usize))
        );
    }
    assert_eq!(
        shortcut_to_action(VK_9, true, false, false),
        Some(BrowserAction::JumpToTab(8))
    );
    assert_eq!(
        shortcut_to_action(VK_L, true, false, false),
        Some(BrowserAction::FocusUrlBar)
    );
    assert_eq!(
        shortcut_to_action(VK_S, false, false, true),
        Some(BrowserAction::ToggleSidebar)
    );
    assert_eq!(shortcut_to_action(VK_B, true, false, false), None);
    assert_eq!(
        shortcut_to_action(VK_B, true, true, false),
        Some(BrowserAction::ToggleBookmarksBar)
    );
    assert_eq!(
        shortcut_to_action(VK_P, false, false, true),
        Some(BrowserAction::TogglePinTab)
    );
    assert_eq!(
        shortcut_to_action_with_char(VK_P, true, false, true, true, None),
        None
    );
    assert_eq!(
        shortcut_to_action(VK_S, true, true, false),
        Some(BrowserAction::ToggleSplitView)
    );
    assert_eq!(
        shortcut_to_action(VK_F, true, false, false),
        Some(BrowserAction::OpenFindBar)
    );
    assert_eq!(
        shortcut_to_action(VK_R, true, false, false),
        Some(BrowserAction::Reload)
    );
    assert_eq!(
        shortcut_to_action(VK_F5, false, false, false),
        Some(BrowserAction::Reload)
    );
    assert_eq!(
        shortcut_to_action(VK_OEM_PLUS, true, false, false),
        Some(BrowserAction::ZoomIn)
    );
    assert_eq!(
        shortcut_to_action(VK_OEM_PLUS, true, true, false),
        Some(BrowserAction::ZoomIn)
    );
    assert_eq!(
        shortcut_to_action(VK_ADD, true, false, false),
        Some(BrowserAction::ZoomIn)
    );
    assert_eq!(
        shortcut_to_action(VK_OEM_MINUS, true, false, false),
        Some(BrowserAction::ZoomOut)
    );
    assert_eq!(
        shortcut_to_action(VK_SUBTRACT, true, false, false),
        Some(BrowserAction::ZoomOut)
    );
    assert_eq!(
        shortcut_to_action(VK_0, true, false, false),
        Some(BrowserAction::ZoomReset)
    );
    assert_eq!(
        shortcut_to_action(VK_NUMPAD0, true, false, false),
        Some(BrowserAction::ZoomReset)
    );
    assert_eq!(
        shortcut_to_action(VK_D, true, false, false),
        Some(BrowserAction::ToggleBookmark)
    );
    assert_eq!(
        shortcut_to_action(VK_N, true, true, false),
        Some(BrowserAction::OpenPrivateWindow)
    );
    assert_eq!(
        shortcut_to_action(VK_F11, false, false, false),
        Some(BrowserAction::ToggleFullscreen)
    );
    assert_eq!(
        shortcut_to_action(VK_F12, false, false, false),
        Some(BrowserAction::OpenDevTools)
    );
    assert_eq!(
        shortcut_to_action(VK_LEFT, false, false, true),
        Some(BrowserAction::GoBack)
    );
    assert_eq!(
        shortcut_to_action(VK_RIGHT, false, false, true),
        Some(BrowserAction::GoForward)
    );
    assert_eq!(
        shortcut_to_action(VK_ESCAPE, false, false, false),
        Some(BrowserAction::Escape)
    );
}

#[test]
fn shortcut_to_action_ignores_unmodified_edit_and_mismatched_modifiers() {
    for vk in [
        VK_T, VK_W, VK_L, VK_B, VK_S, VK_F, VK_R, VK_D, VK_N, VK_1, VK_0, VK_LEFT, VK_RIGHT,
        VK_TAB,
    ] {
        assert_eq!(shortcut_to_action(vk, false, false, false), None);
    }
    for vk in [VK_A, VK_C, VK_V, VK_X, VK_Z] {
        assert_eq!(shortcut_to_action(vk, true, false, false), None);
    }
    assert_eq!(shortcut_to_action(VK_W, true, true, false), None);
    assert_eq!(shortcut_to_action(VK_T, true, false, true), None);
    assert_eq!(shortcut_to_action(VK_TAB, false, false, true), None);
    assert_eq!(shortcut_to_action(VK_F11, true, false, false), None);
    assert_eq!(shortcut_to_action(VK_F12, true, false, false), None);
    assert_eq!(shortcut_to_action(VK_F5, false, false, true), None);
    assert_eq!(shortcut_to_action(VK_LEFT, true, false, false), None);
    assert_eq!(shortcut_to_action(VK_RIGHT, false, true, true), None);
    assert_eq!(shortcut_to_action(VK_ESCAPE, true, false, false), None);
    assert_eq!(shortcut_to_action(VK_ESCAPE, false, true, false), None);

    // Wave 4A & Wave 2A [B18] web-app-safe shortcuts
    assert_eq!(shortcut_to_action(VK_P, true, true, false), Some(BrowserAction::OpenCommandPalette));
    assert_eq!(shortcut_to_action(VK_K, true, false, false), None);
    assert_eq!(shortcut_to_action(VK_N, true, false, false), Some(BrowserAction::NewNormalWindow));
    assert_eq!(shortcut_to_action(VK_H, true, false, false), Some(BrowserAction::OpenHistory));
    assert_eq!(shortcut_to_action(VK_J, true, false, false), Some(BrowserAction::OpenDownloads));
    assert_eq!(shortcut_to_action(VK_OEM_COMMA, true, false, false), Some(BrowserAction::OpenSettingsPage));
    assert_eq!(shortcut_to_action(VK_P, true, false, false), Some(BrowserAction::PrintPage));
    assert_eq!(shortcut_to_action(VK_S, true, false, false), Some(BrowserAction::SavePage));
    assert_eq!(shortcut_to_action(VK_U, true, false, false), Some(BrowserAction::ViewSource));
    assert_eq!(shortcut_to_action(VK_M, false, false, true), Some(BrowserAction::ToggleMuteTab));
    assert_eq!(shortcut_to_action(VK_M, true, false, false), None);
    assert_eq!(shortcut_to_action(VK_R, true, true, false), Some(BrowserAction::HardReload));
    assert_eq!(shortcut_to_action(VK_F5, true, false, false), Some(BrowserAction::HardReload));
    assert_eq!(shortcut_to_action(VK_G, true, false, true), Some(BrowserAction::ToggleGameFlowMode));
    assert_eq!(shortcut_to_action(VK_F3, false, false, false), Some(BrowserAction::FindNext));
    assert_eq!(shortcut_to_action(VK_F3, false, true, false), Some(BrowserAction::FindPrev));
    assert_eq!(shortcut_to_action(VK_G, true, false, false), Some(BrowserAction::FindNext));
    assert_eq!(shortcut_to_action(VK_G, true, true, false), Some(BrowserAction::FindPrev));
    assert_eq!(shortcut_to_action(VK_HOME, false, false, true), Some(BrowserAction::GoHome));
    assert_eq!(shortcut_to_action(VK_D, false, false, true), Some(BrowserAction::FocusUrlBar));
    assert_eq!(shortcut_to_action(VK_F6, false, false, false), Some(BrowserAction::FocusUrlBar));
    assert_eq!(shortcut_to_action(VK_NEXT, true, false, false), Some(BrowserAction::NextTab));
    assert_eq!(shortcut_to_action(VK_PRIOR, true, false, false), Some(BrowserAction::PrevTab));

    // AltGr suppresses all shortcuts (e.g. Turkish Q AltGr+G, @, {, }, [, ], \, |, €).
    assert_eq!(
        shortcut_to_action_with_char(VK_G, true, false, true, true, None),
        None
    );
    assert_eq!(
        shortcut_to_action_with_char(VK_K, true, false, true, true, None),
        None
    );
    // Genuine Ctrl+Alt+G (not AltGr) still toggles Game/Flow mode.
    assert_eq!(
        shortcut_to_action_with_char(VK_G, true, false, true, false, None),
        Some(BrowserAction::ToggleGameFlowMode)
    );
    // Layout-independent mapped characters support Turkish Q/F, DE, FR zoom & settings.
    assert_eq!(
        shortcut_to_action_with_char(0xDF, true, false, false, false, Some('+')),
        Some(BrowserAction::ZoomIn)
    );
    assert_eq!(
        shortcut_to_action_with_char(0xDF, true, true, false, false, Some('=')),
        Some(BrowserAction::ZoomIn)
    );
    assert_eq!(
        shortcut_to_action_with_char(0xDF, true, false, false, false, Some('-')),
        Some(BrowserAction::ZoomOut)
    );
    assert_eq!(
        shortcut_to_action_with_char(0xDF, true, false, false, false, Some(',')),
        Some(BrowserAction::OpenSettingsPage)
    );
    assert_eq!(
        shortcut_to_action_with_char(0xDF, true, true, false, false, Some(',')),
        None
    );
    assert_eq!(
        shortcut_to_action_with_char(0xDF, true, true, false, false, Some('-')),
        None
    );

    // Multi-monitor unplug recovery clamps persisted geometry cleanly inside primary work area.
    let primary = Rect::new(0, 0, 1920, 1040);
    let recovered = compute_restored_window_rect(Some((-2500, -400, 3000, 2000)), primary, 1280, 800, 420, 300);
    assert_eq!(recovered, Rect::new(0, 0, 1920, 1040));
    let kept = compute_restored_window_rect(Some((120, 80, 1200, 720)), primary, 1280, 800, 420, 300);
    assert_eq!(kept, Rect::new(120, 80, 1200, 720));
    let centered = compute_restored_window_rect(None, primary, 1280, 800, 420, 300);
    assert_eq!(centered, Rect::new(320, 120, 1280, 800));
}

#[test]
fn compute_url_edit_rect_clears_lock_icon_and_private_badge() {
    let url_box = Rect::new(200, 5, 400, 26);

    let normal = compute_url_edit_rect(url_box, 1.0, false, false, false);
    assert_eq!(normal.x, 229);
    assert_eq!(normal.right(), 591);
    assert!(normal.y > url_box.y && normal.bottom() < url_box.bottom());
    assert_eq!(normal.h, 20);

    let with_star = compute_url_edit_rect(url_box, 1.0, false, true, false);
    assert_eq!(with_star.x, normal.x);
    assert_eq!(with_star.right(), 572);
    let star_btn = crate::ui::layout::compute_url_bookmark_btn(url_box, 1.0, true);
    assert!(with_star.right() <= star_btn.x - 4);

    let with_star_and_reader = compute_url_edit_rect(url_box, 1.0, false, true, true);
    let reader_btn =
        crate::ui::layout::compute_url_reader_btn(url_box, 1.0, true, star_btn, false);
    assert!(!reader_btn.is_empty());
    assert!(reader_btn.right() < star_btn.x);
    assert!(with_star_and_reader.right() <= reader_btn.x - 4);

    let private = compute_url_edit_rect(url_box, 1.0, true, false, false);
    assert_eq!(private.x, normal.x);
    assert_eq!(private.right(), 543);
    assert_eq!(private.w, normal.w - 48);

    let hidpi_box = Rect::new(300, 8, 600, 39);
    let hidpi_priv = compute_url_edit_rect(hidpi_box, 1.5, true, false, false);
    assert_eq!(hidpi_priv.x, 300 + 14 + 20 + 11);
    assert_eq!(hidpi_priv.right(), 900 - 14 - 63 - 9);
    assert!(hidpi_priv.y > hidpi_box.y && hidpi_priv.bottom() < hidpi_box.bottom());

    let hidpi_star = compute_url_edit_rect(hidpi_box, 1.5, false, true, false);
    let hidpi_star_btn = crate::ui::layout::compute_url_bookmark_btn(hidpi_box, 1.5, true);
    assert!(hidpi_star.right() <= hidpi_star_btn.x - 6);

    let narrow = Rect::new(100, 5, 160, 26);
    assert_eq!(
        compute_url_edit_rect(narrow, 1.0, true, false, false),
        compute_url_edit_rect(narrow, 1.0, false, false, false)
    );

    let ultra_narrow = Rect::new(100, 5, 120, 26);
    assert_eq!(
        compute_url_edit_rect(ultra_narrow, 1.0, false, true, false),
        compute_url_edit_rect(ultra_narrow, 1.0, false, false, false)
    );

    assert_eq!(compute_url_edit_rect(Rect::ZERO, 1.0, false, false, false), Rect::ZERO);
    assert_eq!(
        compute_url_edit_rect(Rect::new(0, 0, 30, 26), 1.0, false, false, false),
        Rect::ZERO
    );
    assert_eq!(
        compute_url_edit_rect(Rect::new(0, 0, 200, 1), 1.0, false, false, false),
        Rect::ZERO
    );
    assert_eq!(compute_url_edit_rect(url_box, f32::NAN, false, false, false), normal);
}

#[test]
fn escape_consumption_and_webview_accelerator_rules() {
    // WebView2 intercepts browser shortcuts, never Escape.
    assert!(should_intercept_webview_accelerator(BrowserAction::NewTab));
    assert!(should_intercept_webview_accelerator(
        BrowserAction::ToggleFullscreen
    ));
    assert!(should_intercept_webview_accelerator(
        BrowserAction::FocusUrlBar
    ));
    assert!(should_intercept_webview_accelerator(
        BrowserAction::GoBack
    ));
    assert!(!should_intercept_webview_accelerator(BrowserAction::Escape));
    assert!(!should_intercept_webview_accelerator(BrowserAction::SavePage));

    // Main loop consumes Escape only when URL edit, user F11 fullscreen, or a popup is active.
    assert!(!should_consume_escape(false, false, false));
    assert!(should_consume_escape(true, false, false));
    assert!(should_consume_escape(false, true, false));
    assert!(should_consume_escape(false, false, true));
}

#[test]
fn apply_pending_nav_direction_syncs_back_forward_without_duplicates() {
    let mut hist = NavHistory::new("https://a.example/");
    hist.push_url("https://b.example/");
    hist.push_url("https://c.example/");
    assert_eq!(hist.index, 2);

    // Native Back matching previous entry (including trailing-slash equivalence) steps index.
    apply_pending_nav_direction(&mut hist, "https://b.example", Some(-1));
    assert_eq!(hist.index, 1);
    assert_eq!(hist.entries.len(), 3);
    assert!(hist.can_go_forward());

    // Native Forward matching next entry steps forward cleanly.
    apply_pending_nav_direction(&mut hist, "https://c.example/", Some(1));
    assert_eq!(hist.index, 2);
    assert_eq!(hist.entries.len(), 3);

    // Back followed by a server redirect mismatch pushes instead of corrupting history.
    apply_pending_nav_direction(&mut hist, "https://login.example/", Some(-1));
    assert_eq!(hist.index, 3);
    assert_eq!(hist.current(), "https://login.example/");

    // Normal navigation (no pending direction) pushes directly.
    apply_pending_nav_direction(&mut hist, "https://d.example/", None);
    assert_eq!(hist.index, 4);
    assert_eq!(hist.entries.len(), 5);
}

#[test]
fn toggle_adblock_paused_domain_handles_www_and_subdomains() {
    let mut paused = BTreeSet::new();
    // Pausing on www.example.com inserts canonical example.com.
    toggle_adblock_paused_domain(&mut paused, "https://www.example.com/news", "www.example.com");
    assert!(paused.contains("example.com"));
    assert!(!paused.contains("www.example.com"));

    // Toggling again from www.example.com unpauses cleanly.
    toggle_adblock_paused_domain(&mut paused, "https://www.example.com/news", "www.example.com");
    assert!(paused.is_empty());

    // Pausing root example.com then toggling on sub.example.com removes matching entry.
    paused.insert("example.com".to_string());
    paused.insert("other.org".to_string());
    toggle_adblock_paused_domain(&mut paused, "https://sub.example.com/", "sub.example.com");
    assert!(!paused.contains("example.com"));
    assert!(paused.contains("other.org"));

    // Single-label remainder after www. is preserved as www.com.
    paused.clear();
    toggle_adblock_paused_domain(&mut paused, "https://www.com/", "www.com");
    assert!(paused.contains("www.com"));
}

#[test]
fn split_pane_for_tab_matches_left_right_or_none() {
    let split = Some(SplitState {
        left: 10,
        right: 20,
        ratio: 0.5,
        focused: SplitPane::Left,
    });
    assert_eq!(split_pane_for_tab(split, 10), Some(SplitPane::Left));
    assert_eq!(split_pane_for_tab(split, 20), Some(SplitPane::Right));
    assert_eq!(split_pane_for_tab(split, 30), None);
    assert_eq!(split_pane_for_tab(None, 10), None);
}

#[test]
fn home_history_and_favicon_domain_helpers_work() {
    let mut hist = NavHistory::new(crate::config::HOME_PAGE_URL);
    hist.push_url("https://example.com/");
    assert!(target_history_is_home(&hist, -1));
    assert!(!target_history_is_home(&hist, 1));
    assert!(!step_history_if_about_blank_home(
        &mut hist,
        "https://example.com/",
        Some(-1)
    ));
    assert!(!step_history_if_about_blank_home(
        &mut hist,
        "about:blank",
        None
    ));
    assert!(step_history_if_about_blank_home(
        &mut hist,
        "ABOUT:BLANK",
        Some(-1)
    ));
    assert_eq!(hist.current(), crate::config::HOME_PAGE_URL);
    assert!(hist.can_go_forward());

    // Forward back to site, then back again to home via non-home check.
    hist.go_forward();
    hist.push_url(crate::config::HOME_PAGE_URL);
    hist.go_back();
    assert!(target_history_is_home(&hist, 1));
    assert!(step_history_if_about_blank_home(
        &mut hist,
        "about:blank",
        Some(1)
    ));
    assert_eq!(hist.current(), crate::config::HOME_PAGE_URL);

    // Favicon cross-domain poisoning guard (strict extract_domain equality).
    assert!(favicon_source_matches_tab(
        "https://GITHUB.COM/login",
        "https://github.com/settings"
    ));
    assert!(!favicon_source_matches_tab(
        "https://www.github.com/login",
        "https://github.com/settings"
    ));
    assert!(!favicon_source_matches_tab(
        "https://a.example/",
        "https://b.example/"
    ));
    assert!(!favicon_source_matches_tab(
        "about:blank",
        "https://example.com/"
    ));
    assert!(!favicon_source_matches_tab(
        "https://example.com/",
        crate::config::HOME_PAGE_URL
    ));

    // All internal routes are recognized by target_history_is_home & about:blank# fragments.
    let mut int_hist = NavHistory::new(crate::config::SETTINGS_PAGE_URL);
    int_hist.push_url("https://example.com/");
    assert!(target_history_is_home(&int_hist, -1));
    assert!(step_history_if_about_blank_home(
        &mut int_hist,
        "about:blank#gorunum",
        Some(-1)
    ));
    assert_eq!(int_hist.current(), crate::config::SETTINGS_PAGE_URL);
}

#[cfg(windows)]
#[test]
fn internal_page_message_route_authorization_blocks_cross_route_access() {
    use crate::config::{
        CRASH_PAGE_URL, DOWNLOADS_PAGE_URL, HISTORY_PAGE_URL, HOME_PAGE_URL, PASSWORDS_PAGE_URL,
        SETTINGS_PAGE_URL,
    };
    use crate::internal_pages::InternalPageMessage;
    use super::internal_bridge::is_message_allowed_for_route;

    let reveal_pw = InternalPageMessage::RevealPassword { id: 1 };
    let copy_pw = InternalPageMessage::CopyPassword { id: 1 };
    let clear_pw = InternalPageMessage::ClearAllPasswords;
    let open_dl = InternalPageMessage::OpenDownload { id: 1 };
    let cancel_dl = InternalPageMessage::CancelDownload { id: 1 };
    let clear_data = InternalPageMessage::ClearBrowsingData {
        history: true,
        cookies: false,
        cache: false,
        range_hours: None,
    };
    let toggle_adblock = InternalPageMessage::SetToggle {
        key: "adblock_enabled".to_string(),
        value: true,
    };
    let reload = InternalPageMessage::ReloadTab;
    let go_home = InternalPageMessage::GoHome;
    let nav = InternalPageMessage::Navigate {
        url: "https://example.com/".to_string(),
    };

    // SETTINGS allows settings + navigate, rejects passwords/downloads/history.
    assert!(is_message_allowed_for_route(SETTINGS_PAGE_URL, &toggle_adblock));
    assert!(is_message_allowed_for_route(SETTINGS_PAGE_URL, &nav));
    assert!(!is_message_allowed_for_route(SETTINGS_PAGE_URL, &reveal_pw));
    assert!(!is_message_allowed_for_route(SETTINGS_PAGE_URL, &copy_pw));
    assert!(!is_message_allowed_for_route(SETTINGS_PAGE_URL, &clear_pw));
    assert!(!is_message_allowed_for_route(SETTINGS_PAGE_URL, &open_dl));
    assert!(!is_message_allowed_for_route(SETTINGS_PAGE_URL, &cancel_dl));
    assert!(!is_message_allowed_for_route(SETTINGS_PAGE_URL, &clear_data));

    // PASSWORDS allows vault + navigate only.
    assert!(is_message_allowed_for_route(PASSWORDS_PAGE_URL, &reveal_pw));
    assert!(is_message_allowed_for_route(PASSWORDS_PAGE_URL, &copy_pw));
    assert!(is_message_allowed_for_route(PASSWORDS_PAGE_URL, &clear_pw));
    assert!(is_message_allowed_for_route(PASSWORDS_PAGE_URL, &nav));
    assert!(!is_message_allowed_for_route(PASSWORDS_PAGE_URL, &open_dl));
    assert!(!is_message_allowed_for_route(PASSWORDS_PAGE_URL, &toggle_adblock));

    // HISTORY allows history + navigate only.
    assert!(is_message_allowed_for_route(HISTORY_PAGE_URL, &clear_data));
    assert!(is_message_allowed_for_route(HISTORY_PAGE_URL, &nav));
    assert!(!is_message_allowed_for_route(HISTORY_PAGE_URL, &reveal_pw));
    assert!(!is_message_allowed_for_route(HISTORY_PAGE_URL, &open_dl));

    // DOWNLOADS allows downloads + navigate only.
    assert!(is_message_allowed_for_route(DOWNLOADS_PAGE_URL, &open_dl));
    assert!(is_message_allowed_for_route(DOWNLOADS_PAGE_URL, &cancel_dl));
    assert!(is_message_allowed_for_route(DOWNLOADS_PAGE_URL, &nav));
    assert!(!is_message_allowed_for_route(DOWNLOADS_PAGE_URL, &reveal_pw));
    assert!(!is_message_allowed_for_route(DOWNLOADS_PAGE_URL, &clear_data));

    // CRASH allows ReloadTab, GoHome, Navigate only.
    assert!(is_message_allowed_for_route(CRASH_PAGE_URL, &reload));
    assert!(is_message_allowed_for_route(CRASH_PAGE_URL, &go_home));
    assert!(is_message_allowed_for_route(CRASH_PAGE_URL, &nav));
    assert!(!is_message_allowed_for_route(CRASH_PAGE_URL, &reveal_pw));
    assert!(!is_message_allowed_for_route(CRASH_PAGE_URL, &open_dl));
    assert!(!is_message_allowed_for_route(CRASH_PAGE_URL, &toggle_adblock));

    // HOME rejects InternalPageMessage routes.
    assert!(!is_message_allowed_for_route(HOME_PAGE_URL, &toggle_adblock));
    assert!(!is_message_allowed_for_route("https://example.com/", &nav));

    // Wave 3 route authorization for 5 new settings, SearchPasswords, and OpenNewTab.
    let new_settings_msgs = [
        InternalPageMessage::SetStartupBehavior {
            behavior: crate::config::StartupBehavior::OpenHomepage,
        },
        InternalPageMessage::SetNewTabBehavior {
            behavior: crate::config::NewTabBehavior::Blank,
        },
        InternalPageMessage::SetAutoSleepMinutes { minutes: 5 },
        InternalPageMessage::SetWorkspaceGraceSeconds { seconds: 45 },
        InternalPageMessage::AddNeverSleepDomain {
            domain: "labs.google".to_string(),
        },
        InternalPageMessage::RemoveNeverSleepDomain {
            domain: "labs.google".to_string(),
        },
        InternalPageMessage::SetAnimationSpeed {
            speed: crate::config::AnimationSpeed::Smooth,
        },
    ];
    for msg in &new_settings_msgs {
        assert!(is_message_allowed_for_route(SETTINGS_PAGE_URL, msg));
        assert!(!is_message_allowed_for_route(PASSWORDS_PAGE_URL, msg));
        assert!(!is_message_allowed_for_route(HISTORY_PAGE_URL, msg));
        assert!(!is_message_allowed_for_route(DOWNLOADS_PAGE_URL, msg));
        assert!(!is_message_allowed_for_route(CRASH_PAGE_URL, msg));
        assert!(!is_message_allowed_for_route(HOME_PAGE_URL, msg));
    }

    let search_pw = InternalPageMessage::SearchPasswords {
        query: "github".to_string(),
    };
    assert!(is_message_allowed_for_route(PASSWORDS_PAGE_URL, &search_pw));
    assert!(!is_message_allowed_for_route(SETTINGS_PAGE_URL, &search_pw));
    assert!(!is_message_allowed_for_route(HISTORY_PAGE_URL, &search_pw));
    assert!(!is_message_allowed_for_route(DOWNLOADS_PAGE_URL, &search_pw));

    let open_new = InternalPageMessage::OpenNewTab {
        url: "https://example.com/".to_string(),
    };
    assert!(is_message_allowed_for_route(HISTORY_PAGE_URL, &open_new));
    assert!(!is_message_allowed_for_route(SETTINGS_PAGE_URL, &open_new));
    assert!(!is_message_allowed_for_route(PASSWORDS_PAGE_URL, &open_new));
    assert!(!is_message_allowed_for_route(DOWNLOADS_PAGE_URL, &open_new));

    let import_all = InternalPageMessage::ImportChromeAll { profile_id: None };
    assert!(is_message_allowed_for_route(SETTINGS_PAGE_URL, &import_all));
    assert!(is_message_allowed_for_route(PASSWORDS_PAGE_URL, &import_all));
    assert!(!is_message_allowed_for_route(HISTORY_PAGE_URL, &import_all));
    assert!(!is_message_allowed_for_route(DOWNLOADS_PAGE_URL, &import_all));
    assert!(!is_message_allowed_for_route(CRASH_PAGE_URL, &import_all));
    assert!(!is_message_allowed_for_route(HOME_PAGE_URL, &import_all));

    let import_csv = InternalPageMessage::ImportPasswordsCsv;
    assert!(is_message_allowed_for_route(SETTINGS_PAGE_URL, &import_csv));
    assert!(is_message_allowed_for_route(PASSWORDS_PAGE_URL, &import_csv));
    assert!(!is_message_allowed_for_route(HISTORY_PAGE_URL, &import_csv));
    assert!(!is_message_allowed_for_route(DOWNLOADS_PAGE_URL, &import_csv));
    assert!(!is_message_allowed_for_route(HOME_PAGE_URL, &import_csv));

    // Wave 3A route authorization & helper checks.
    let set_perm = InternalPageMessage::SetSitePermission {
        origin: "https://meet.example".to_string(),
        permission: "microphone".to_string(),
        allowed: false,
    };
    assert!(is_message_allowed_for_route(SETTINGS_PAGE_URL, &set_perm));
    assert!(!is_message_allowed_for_route(HISTORY_PAGE_URL, &set_perm));

    let open_default = InternalPageMessage::OpenDefaultAppsSettings;
    assert!(is_message_allowed_for_route(SETTINGS_PAGE_URL, &open_default));
    assert!(!is_message_allowed_for_route(PASSWORDS_PAGE_URL, &open_default));

    let search_hist = InternalPageMessage::SearchHistory {
        query: "rust".to_string(),
    };
    assert!(is_message_allowed_for_route(HISTORY_PAGE_URL, &search_hist));
    assert!(!is_message_allowed_for_route(SETTINGS_PAGE_URL, &search_hist));
    assert!(!is_message_allowed_for_route(PASSWORDS_PAGE_URL, &search_hist));
}

#[cfg(windows)]
#[test]
fn wave3a_search_engine_display_label_and_default_browser_prog_id() {
    use crate::config::SearchEngine;
    use super::internal_bridge::search_engine_display_label;
    use super::win32_helpers::is_anvil_prog_id;

    assert_eq!(search_engine_display_label(SearchEngine::Google, None), "Google");
    assert_eq!(
        search_engine_display_label(SearchEngine::Google, Some("https://kagi.com/search?q={query}")),
        "kagi.com"
    );
    assert_eq!(
        search_engine_display_label(SearchEngine::Brave, Some("https://www.startpage.com/do/search?q={query}")),
        "startpage.com"
    );
    assert_eq!(
        search_engine_display_label(SearchEngine::Bing, Some("not valid ::: url")),
        "Özel Arama"
    );

    assert!(is_anvil_prog_id("AnvilBrowserURL"));
    assert!(is_anvil_prog_id("anvilbrowserurl"));
    assert!(is_anvil_prog_id("AnvilBrowserHTML"));
    assert!(!is_anvil_prog_id("ChromeHTML"));
    assert!(!is_anvil_prog_id("MSEdgeHTM"));
    assert!(!is_anvil_prog_id(""));
}

#[cfg(windows)]
#[test]
fn load_home_favicon_data_uri_accepts_large_png_and_downscales() {
    use std::time::{SystemTime, UNIX_EPOCH};
    use super::win32_helpers::{favicon_cache_path, load_home_favicon_data_uri, read_file_bounded_utf8};

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "anvil_wave3_fav_test_{}_{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();

    // Create a noisy 256x256 PNG that exceeds 32 KB on disk (> 32 KB, < 1 MiB).
    let mut img = image::RgbaImage::new(256, 256);
    for (x, y, px) in img.enumerate_pixels_mut() {
        let v = x.wrapping_mul(37).wrapping_add(y.wrapping_mul(17)).wrapping_add((x ^ y).wrapping_mul(7));
        *px = image::Rgba([(v & 0xFF) as u8, ((v >> 3) & 0xFF) as u8, ((v >> 6) & 0xFF) as u8, 255]);
    }
    let mut png_bytes = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
        .unwrap();
    assert!(png_bytes.len() > 32 * 1024, "expected >32KB PNG, got {}", png_bytes.len());

    let path = favicon_cache_path(&dir, "large.example");
    std::fs::write(&path, &png_bytes).unwrap();
    let uri = load_home_favicon_data_uri(&dir, "large.example").expect("should downscale large png");
    assert!(uri.starts_with("data:image/png;base64,"));
    assert!(uri.len() < 16 * 1024, "expected compact downscaled data uri, got {}", uri.len());

    // Verify bounded UTF-8 file reader rejects oversized files.
    let txt_path = dir.join("tiny.txt");
    std::fs::write(&txt_path, "hello world").unwrap();
    assert_eq!(
        read_file_bounded_utf8(&txt_path, 64, "too big").as_deref(),
        Ok("hello world")
    );
    assert_eq!(
        read_file_bounded_utf8(&txt_path, 5, "too big"),
        Err("too big".to_string())
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn expanded_dangerous_download_extensions_are_flagged_case_insensitively() {
    use super::internal_bridge::is_dangerous_download_ext;

    for ext in [
        "exe", "msi", "bat", "cmd", "ps1", "vbs", "scr", "com", "pif", "lnk", "hta", "js", "jse",
        "wsf", "wsh", "reg", "jar", "msc", "cpl", "dll", "iso", "vhd", "vhdx", "appx", "msix",
        "url", "scf", "vbe", "chm", "msp", "ps1xml", "psm1", "psd1", "inf", "diagcab",
    ] {
        assert!(
            is_dangerous_download_ext(&format!("C:\\Downloads\\file.{ext}")),
            "expected .{ext} to be dangerous"
        );
        assert!(
            is_dangerous_download_ext(&format!("C:\\Downloads\\FILE.{}", ext.to_ascii_uppercase())),
            "expected .{} to be dangerous",
            ext.to_ascii_uppercase()
        );
    }

    for safe in ["pdf", "png", "jpg", "txt", "zip", "docx", "mp4", "csv"] {
        assert!(
            !is_dangerous_download_ext(&format!("C:\\Downloads\\doc.{safe}")),
            "expected .{safe} to be safe"
        );
    }
    assert!(!is_dangerous_download_ext("C:\\Downloads\\README"));
}

#[test]
fn take_screenshot_shortcut_and_zoom_domain_switch_logic_work() {
    assert_eq!(
        shortcut_to_action(VK_X, true, true, false),
        Some(BrowserAction::TakeScreenshot)
    );
    // Ctrl+X remains native cut and AltGr suppresses Ctrl+Shift+X.
    assert_eq!(shortcut_to_action(VK_X, true, false, false), None);
    assert_eq!(
        shortcut_to_action_with_char(VK_X, true, true, false, true, None),
        None
    );

    let stored = |host: &str| match host {
        "zoomed.example" => Some(1.4),
        "other.example" => Some(0.8),
        _ => None,
    };

    // Same-host sub-navigation does NOT overwrite manual zoom.
    assert_eq!(
        compute_zoom_on_url_change(
            "https://www.zoomed.example/a",
            "https://zoomed.example/b",
            1.7,
            1.0,
            stored
        ),
        None
    );

    // Navigating from a zoomed domain to an unzoomed domain restores default 1.0.
    assert_eq!(
        compute_zoom_on_url_change(
            "https://zoomed.example/a",
            "https://plain.example/",
            1.4,
            1.0,
            stored
        ),
        Some(1.0)
    );

    // Navigating to a domain with saved zoom applies it.
    assert_eq!(
        compute_zoom_on_url_change(
            "https://plain.example/",
            "https://other.example/home",
            1.0,
            1.0,
            stored
        ),
        Some(0.8)
    );

    // Navigating from zoomed domain to internal page restores default.
    assert_eq!(
        compute_zoom_on_url_change(
            "https://zoomed.example/",
            "anvil://settings",
            1.4,
            1.0,
            stored
        ),
        Some(1.0)
    );

    // Already at target zoom -> no redundant update.
    assert_eq!(
        compute_zoom_on_url_change(
            "https://plain.example/",
            "https://zoomed.example/",
            1.4,
            1.0,
            stored
        ),
        None
    );
}

#[cfg(windows)]
#[test]
fn permission_queue_pruning_and_live_skipping_work() {
    use std::collections::VecDeque;
    use super::app_core::PendingPermissionUi;
    use super::app_popups::{pop_next_live_permission, prune_permissions_for_tabs};

    let req = |request_id, tab_id| PendingPermissionUi {
        request_id,
        tab_id,
        origin: format!("https://site{tab_id}.example"),
        permission: "notifications".to_string(),
    };

    let mut active = Some(req(1, 10));
    let mut queue = VecDeque::from([req(2, 10), req(3, 20), req(4, 30)]);

    // Pruning an unrelated tab leaves active and queue intact.
    assert!(prune_permissions_for_tabs(&mut active, &mut queue, &[99]).is_none());
    assert_eq!(active.as_ref().map(|p| p.request_id), Some(1));
    assert_eq!(queue.len(), 3);

    // Pruning tab 10 clears active and removes queued prompt for tab 10.
    let cleared = prune_permissions_for_tabs(&mut active, &mut queue, &[10]);
    assert_eq!(cleared.map(|p| p.request_id), Some(1));
    assert!(active.is_none());
    assert_eq!(
        queue.iter().map(|p| p.request_id).collect::<Vec<_>>(),
        vec![3, 4]
    );

    // pop_next_live_permission dismisses sleeping/closed tabs and returns the next live tab.
    let (next, skipped) = pop_next_live_permission(&mut queue, |tid| tid == 30);
    assert_eq!(skipped, vec![3]);
    assert_eq!(next.map(|p| p.request_id), Some(4));
    assert!(queue.is_empty());

    // Multi-tab workspace deletion prunes all matching tabs at once.
    let mut active2 = Some(req(10, 50));
    let mut queue2 = VecDeque::from([req(11, 51), req(12, 52), req(13, 53)]);
    let cleared2 = prune_permissions_for_tabs(&mut active2, &mut queue2, &[50, 52]);
    assert_eq!(cleared2.map(|p| p.request_id), Some(10));
    assert_eq!(
        queue2.iter().map(|p| p.request_id).collect::<Vec<_>>(),
        vec![11, 13]
    );
}

#[cfg(windows)]
#[test]
fn private_completed_downloads_cap_at_six_and_active_count_precedes_truncation() {
    use std::collections::VecDeque;
    use super::app_core::{PrivateDownloadRecord, MAX_PRIVATE_DOWNLOAD_RECORDS};
    use super::app_popups::{finalize_downloads_popover_model, push_private_completed_download};
    use crate::ui::popups::DownloadFlyoutItem;

    let mut records = VecDeque::new();
    for i in 1..=8u64 {
        push_private_completed_download(
            &mut records,
            PrivateDownloadRecord {
                download_id: i,
                filename: format!("file-{i}.zip"),
                dest_path: format!("C:\\Downloads\\file-{i}.zip"),
                status: "completed".to_string(),
            },
        );
    }
    assert_eq!(records.len(), MAX_PRIVATE_DOWNLOAD_RECORDS);
    assert_eq!(records.front().map(|r| r.download_id), Some(8));
    assert_eq!(records.back().map(|r| r.download_id), Some(3));

    // Re-emitting an existing download_id moves it to the front without duplicating.
    push_private_completed_download(
        &mut records,
        PrivateDownloadRecord {
            download_id: 5,
            filename: "file-5.zip".to_string(),
            dest_path: "C:\\Downloads\\file-5.zip".to_string(),
            status: "completed".to_string(),
        },
    );
    assert_eq!(records.len(), MAX_PRIVATE_DOWNLOAD_RECORDS);
    assert_eq!(records.front().map(|r| r.download_id), Some(5));

    // active_count counts active/paused items across all rows BEFORE truncating to 6.
    let items: Vec<DownloadFlyoutItem> = (0..9u64)
        .map(|i| DownloadFlyoutItem {
            db_id: None,
            download_id: Some(i),
            filename: format!("dl-{i}.bin"),
            status: if i == 7 {
                "paused".to_string()
            } else {
                "in_progress".to_string()
            },
            progress_percent: Some(50),
            bytes_received: 50,
            total_bytes: Some(100),
            dest_path: String::new(),
            file_exists: false,
        })
        .collect();
    let model = finalize_downloads_popover_model(items, true);
    assert_eq!(model.items.len(), 6);
    assert_eq!(model.active_count, 9);
    assert!(model.is_private);
}

#[test]
fn close_confirm_prompt_warns_on_multiple_tabs_and_active_downloads_and_skips_update_shutdown() {
    use super::wnd_proc::{build_close_confirm_prompt, count_meaningful_open_tabs};

    // Default fresh session (3 workspaces, each with 1 untouched anvil://home placeholder)
    // counts as 1 tab so closing a fresh window never prompts unexpectedly.
    let mut session = crate::session::BrowserSession::new_default(1000);
    assert_eq!(count_meaningful_open_tabs(&session), 1);

    // Opening a second tab in the active workspace raises count to 2 -> triggers confirmation.
    session.open_tab("https://example.com".to_string(), 1001);
    assert_eq!(count_meaningful_open_tabs(&session), 2);

    // Navigating an inactive workspace's single tab to a real URL also counts it.
    let ws2_id = session.workspaces()[1].id;
    let ws2_tab = session.workspaces()[1].tabs[0].id;
    session.record_navigation(ws2_tab, "https://www.youtube.com/", "YouTube".to_string());
    assert_eq!(session.workspaces()[1].id, ws2_id);
    assert_eq!(count_meaningful_open_tabs(&session), 3);

    // Single tab without active downloads closes immediately (also keeps smoke test non-blocking).
    assert!(build_close_confirm_prompt(1, false, true, false).is_none());

    // Multiple tabs warn with exact tab count.
    let (title, body) = build_close_confirm_prompt(5, false, true, false).unwrap();
    assert!(title.contains("Sekme"));
    assert!(body.contains("5 açık sekme"));
    assert!(body.contains("emin misiniz"));

    // Multiple tabs + active downloads show a single combined warning.
    let (title_both, body_both) = build_close_confirm_prompt(4, true, true, false).unwrap();
    assert_eq!(title_both, "Tarayıcıyı Kapat");
    assert!(body_both.contains("4 açık sekme"));
    assert!(body_both.contains("indirmeler"));

    // Active download with single tab still warns.
    let (title_dl, _) = build_close_confirm_prompt(1, true, false, false).unwrap();
    assert_eq!(title_dl, "Aktif İndirme Uyarısı");

    // Disabled multi-tab confirmation skips warning when no downloads are active.
    assert!(build_close_confirm_prompt(6, false, false, false).is_none());

    // Auto-updater or post-merge auto-close shutdown never blocks on confirmation.
    assert!(build_close_confirm_prompt(12, true, true, true).is_none());
}

#[cfg(windows)]
#[test]
fn encode_rgba_as_cf_dib_emits_valid_bottom_up_32bit_header_and_pixels() {
    use super::win32_helpers::{encode_rgba_as_cf_dib, is_screenshot_png_path};

    // 2x2 straight RGBA:
    // top row:    (red,   green)
    // bottom row: (blue,  amber@alpha=128)
    let rgba = [
        255, 0, 0, 255, 0, 255, 0, 255, // row 0 (top)
        0, 0, 255, 255, 240, 120, 30, 128, // row 1 (bottom)
    ];
    let dib = encode_rgba_as_cf_dib(2, 2, &rgba).expect("valid 2x2 DIB");
    assert_eq!(dib.len(), 40 + 2 * 2 * 4);
    assert_eq!(u32::from_le_bytes(dib[0..4].try_into().unwrap()), 40); // biSize
    assert_eq!(i32::from_le_bytes(dib[4..8].try_into().unwrap()), 2); // biWidth
    assert_eq!(i32::from_le_bytes(dib[8..12].try_into().unwrap()), 2); // biHeight (bottom-up)
    assert_eq!(u16::from_le_bytes(dib[12..14].try_into().unwrap()), 1); // biPlanes
    assert_eq!(u16::from_le_bytes(dib[14..16].try_into().unwrap()), 32); // biBitCount
    assert_eq!(u32::from_le_bytes(dib[16..20].try_into().unwrap()), 0); // BI_RGB
    assert_eq!(u32::from_le_bytes(dib[20..24].try_into().unwrap()), 16); // biSizeImage

    // DIB row 0 = source bottom row in BGRA order.
    assert_eq!(&dib[40..44], &[255, 0, 0, 255]); // blue
    assert_eq!(&dib[44..48], &[30, 120, 240, 128]); // amber
    // DIB row 1 = source top row in BGRA order.
    assert_eq!(&dib[48..52], &[0, 0, 255, 255]); // red
    assert_eq!(&dib[52..56], &[0, 255, 0, 255]); // green

    // Invalid dimensions or mismatched lengths rejected cleanly.
    assert!(encode_rgba_as_cf_dib(0, 2, &[]).is_none());
    assert!(encode_rgba_as_cf_dib(2, 0, &[]).is_none());
    assert!(encode_rgba_as_cf_dib(2, 2, &rgba[..12]).is_none());

    // PNG path guard enforces case-insensitive .png extension AND existing file.
    let dir = std::env::temp_dir().join(format!(
        "anvil_ss_guard_{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let png_path = dir.join("shot.PNG");
    let exe_path = dir.join("bad.exe");
    std::fs::write(&png_path, b"stub").unwrap();
    std::fs::write(&exe_path, b"stub").unwrap();
    assert!(is_screenshot_png_path(&png_path.to_string_lossy()));
    assert!(!is_screenshot_png_path(&exe_path.to_string_lossy()));
    assert!(!is_screenshot_png_path(&dir.join("missing.png").to_string_lossy()));
    assert!(!is_screenshot_png_path(""));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[test]
fn wave2_aggregate_download_progress_bookmark_slots_reorder_and_pinned_tab_guards() {
    use super::app_core::{compute_aggregate_download_progress, compute_bookmark_reorder_urls};
    use crate::storage::Bookmark;
    use crate::ui::{build_bookmark_bar_slots, BookmarkBarSlot};

    // 1. Mixed known + unknown totals still report percentage for known downloads.
    assert_eq!(compute_aggregate_download_progress(&[]), (0, None, false));
    assert_eq!(
        compute_aggregate_download_progress(&[(500, None)]),
        (1, None, true)
    );
    assert_eq!(
        compute_aggregate_download_progress(&[(500, None), (250, Some(500))]),
        (2, Some(50), false)
    );
    assert_eq!(
        compute_aggregate_download_progress(&[(300, Some(1000)), (700, Some(1000))]),
        (2, Some(50), false)
    );

    // 2. Bookmarks bar slots group top-level "Genel" / empty items first, then deterministic folders.
    let raw = vec![
        Bookmark {
            id: 1,
            url: "https://a.example/".to_string(),
            title: "A".to_string(),
            group_name: "Genel".to_string(),
            created_ms: 1,
        },
        Bookmark {
            id: 2,
            url: "https://f1.example/".to_string(),
            title: "F1".to_string(),
            group_name: "İş".to_string(),
            created_ms: 2,
        },
        Bookmark {
            id: 3,
            url: "https://b.example/".to_string(),
            title: "B".to_string(),
            group_name: "".to_string(),
            created_ms: 3,
        },
        Bookmark {
            id: 4,
            url: "https://f2.example/".to_string(),
            title: "F2".to_string(),
            group_name: "İş".to_string(),
            created_ms: 4,
        },
        Bookmark {
            id: 5,
            url: "https://c.example/".to_string(),
            title: "C".to_string(),
            group_name: "Genel".to_string(),
            created_ms: 5,
        },
    ];
    let slots = build_bookmark_bar_slots(&raw);
    assert_eq!(slots.len(), 4);
    assert!(matches!(&slots[0], BookmarkBarSlot::Item(b) if b.url == "https://a.example/"));
    assert!(matches!(&slots[1], BookmarkBarSlot::Item(b) if b.url == "https://b.example/"));
    assert!(matches!(&slots[2], BookmarkBarSlot::Item(b) if b.url == "https://c.example/"));
    assert!(matches!(
        &slots[3],
        BookmarkBarSlot::Folder { group_name, items } if group_name == "İş" && items.len() == 2
    ));

    // Reorder top-level items cleanly using insertion-gap semantics (0..=top_level_count);
    // folder slot index beyond top-level count is rejected.
    // [A(0), B(1), C(2)]:
    // Drag A before C (insert_before=2) -> [B, A, C]
    assert_eq!(
        compute_bookmark_reorder_urls(&slots, 0, 2),
        Some(vec![
            "https://b.example/".to_string(),
            "https://a.example/".to_string(),
            "https://c.example/".to_string(),
        ])
    );
    // Drag A after C (insert_before=3) -> [B, C, A]
    assert_eq!(
        compute_bookmark_reorder_urls(&slots, 0, 3),
        Some(vec![
            "https://b.example/".to_string(),
            "https://c.example/".to_string(),
            "https://a.example/".to_string(),
        ])
    );
    // Drag A before B (insert_before=1) -> no-op (None)
    assert_eq!(compute_bookmark_reorder_urls(&slots, 0, 1), None);
    // Drag A before A (insert_before=0) -> no-op (None)
    assert_eq!(compute_bookmark_reorder_urls(&slots, 0, 0), None);
    // Drag C before A (insert_before=0) -> [C, A, B]
    assert_eq!(
        compute_bookmark_reorder_urls(&slots, 2, 0),
        Some(vec![
            "https://c.example/".to_string(),
            "https://a.example/".to_string(),
            "https://b.example/".to_string(),
        ])
    );
    // Out-of-bounds insertion gap past top-level items (4 > 3) or dragging folder slot (3) -> None
    assert_eq!(compute_bookmark_reorder_urls(&slots, 0, 4), None);
    assert_eq!(compute_bookmark_reorder_urls(&slots, 3, 0), None);

    // 3. Pinned tabs are excluded from "Close tabs to right" / "Close other tabs" eligibility.
    let mut sess = crate::session::BrowserSession::new_default(1000);
    let t1 = sess.focused_tab_id();
    let t2 = sess.open_tab("https://two.example/".to_string(), 1001);
    let _ = sess.toggle_pin(t2);
    let tabs = &sess.active_workspace().tabs;
    let pos_t1 = tabs.iter().position(|t| t.id == t1).unwrap();
    let has_right_for_t1 = tabs[pos_t1 + 1..].iter().any(|t| !t.pinned);
    let has_other_for_t1 = tabs.iter().any(|t| t.id != t1 && !t.pinned);
    assert!(!has_right_for_t1, "pinned tab to the right must not enable close-right");
    assert!(!has_other_for_t1, "only pinned other tab must not enable close-others");
    let t3 = sess.open_tab("https://three.example/".to_string(), 1002);
    let tabs2 = &sess.active_workspace().tabs;
    let pos_t1_after = tabs2.iter().position(|t| t.id == t1).unwrap();
    assert!(tabs2[pos_t1_after + 1..].iter().any(|t| !t.pinned));
    assert!(tabs2.iter().any(|t| t.id != t3 && !t.pinned));
}

#[test]
fn wave3_expand_ctrl_enter_url_and_shortcuts() {
    // 1. Ctrl+Enter bare-token expansion.
    assert_eq!(expand_ctrl_enter_url("github"), "https://www.github.com/");
    assert_eq!(expand_ctrl_enter_url("  reddit  "), "https://www.reddit.com/");
    assert_eq!(expand_ctrl_enter_url("my-site"), "https://www.my-site.com/");
    assert_eq!(expand_ctrl_enter_url("example.org"), "example.org");
    assert_eq!(expand_ctrl_enter_url("https://foo"), "https://foo");
    assert_eq!(expand_ctrl_enter_url("foo/bar"), "foo/bar");
    assert_eq!(expand_ctrl_enter_url("foo\\bar"), "foo\\bar");
    assert_eq!(expand_ctrl_enter_url("foo@evil"), "foo@evil");
    assert_eq!(expand_ctrl_enter_url("foo?x"), "foo?x");
    assert_eq!(expand_ctrl_enter_url("foo#frag"), "foo#frag");
    assert_eq!(expand_ctrl_enter_url("-foo"), "-foo");
    assert_eq!(expand_ctrl_enter_url("foo-"), "foo-");
    assert_eq!(expand_ctrl_enter_url("foo\x07bar"), "foo\x07bar");
    assert_eq!(expand_ctrl_enter_url("rust lang"), "rust lang");
    assert_eq!(expand_ctrl_enter_url("   "), "");

    // 2. Ctrl+Shift+Del -> ClearBrowsingData.
    assert_eq!(
        shortcut_to_action(VK_DELETE, true, true, false),
        Some(BrowserAction::ClearBrowsingData)
    );
    assert_eq!(shortcut_to_action(VK_DELETE, true, false, false), None);

    // 3. Ctrl+Alt+1..9 and AltGr-safe Ctrl+Shift+Alt+1..9 -> SwitchWorkspace(0..=8),
    // Ctrl+Alt+Left/Right -> Prev/NextWorkspace.
    for digit in 0..9u16 {
        assert_eq!(
            shortcut_to_action(VK_1 + digit, true, false, true),
            Some(BrowserAction::SwitchWorkspace(digit as usize))
        );
        assert_eq!(
            shortcut_to_action(VK_1 + digit, true, true, true),
            Some(BrowserAction::SwitchWorkspace(digit as usize))
        );
        // AltGr chords must NEVER fire workspace switching.
        assert_eq!(
            shortcut_to_action_with_char(VK_1 + digit, true, false, true, true, None),
            None
        );
        assert_eq!(
            shortcut_to_action_with_char(VK_1 + digit, true, true, true, true, None),
            None
        );
    }
    assert_eq!(
        shortcut_to_action(VK_LEFT, true, false, true),
        Some(BrowserAction::PrevWorkspace)
    );
    assert_eq!(
        shortcut_to_action(VK_RIGHT, true, false, true),
        Some(BrowserAction::NextWorkspace)
    );
    assert_eq!(
        shortcut_to_action_with_char(VK_LEFT, true, false, true, true, None),
        None
    );
    assert_eq!(
        shortcut_to_action_with_char(VK_RIGHT, true, false, true, true, None),
        None
    );
    // Existing Ctrl+Alt+G Game Mode shortcut stays intact.
    assert_eq!(
        shortcut_to_action(VK_G, true, false, true),
        Some(BrowserAction::ToggleGameFlowMode)
    );
}

#[cfg(windows)]
#[test]
fn wave3_sanitize_url_bar_paste_handles_wrapped_urls_queries_nuls_and_length_cap() {
    use super::wnd_proc::sanitize_url_bar_paste;

    // Wrapped URLs join cleanly without inserting spaces.
    assert_eq!(
        sanitize_url_bar_paste("  https://example.com/very/long/\r\npath?a=1&\nb=2  "),
        "https://example.com/very/long/path?a=1&b=2"
    );
    assert_eq!(
        sanitize_url_bar_paste("HTTP://example.org/\npage"),
        "HTTP://example.org/page"
    );
    assert_eq!(
        sanitize_url_bar_paste("anvil://settings\r\n#gizlilik"),
        "anvil://settings#gizlilik"
    );
    assert_eq!(
        sanitize_url_bar_paste("www.example.com/\nfoo\r\n/bar"),
        "www.example.com/foo/bar"
    );
    assert_eq!(
        sanitize_url_bar_paste("file:///C:/Users/\ntest.html"),
        "file:///C:/Users/test.html"
    );

    // Multiline search queries collapse whitespace/newlines into single spaces.
    assert_eq!(
        sanitize_url_bar_paste("  rust\r\n   borrow\n\tchecker  "),
        "rust borrow checker"
    );
    // URL prefix followed by prose spaces collapses whitespace instead of merging words.
    assert_eq!(
        sanitize_url_bar_paste("https://example.com is great\nsecond line"),
        "https://example.com is great second line"
    );

    // Strips NUL bytes and caps at 8192 characters.
    assert_eq!(sanitize_url_bar_paste("abc\0def\0"), "abcdef");
    assert_eq!(sanitize_url_bar_paste("  \r\n\0\t  "), "");
    let oversized = "a".repeat(10_000);
    assert_eq!(sanitize_url_bar_paste(&oversized).chars().count(), 8192);
}

#[cfg(windows)]
#[test]
fn wave3_resolve_dropped_path_to_url_validates_local_files_url_shortcuts_and_rejects_unc() {
    use std::path::Path;
    use super::wnd_proc::resolve_dropped_path_to_url;

    // Reject UNC / SMB paths unconditionally.
    assert_eq!(
        resolve_dropped_path_to_url(Path::new(r"\\server\share\doc.pdf")),
        None
    );
    assert_eq!(
        resolve_dropped_path_to_url(Path::new("//server/share/index.html")),
        None
    );

    let dir = std::env::temp_dir().join(format!("anvil_drop_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();

    // Local .html and .pdf files convert to safe file:// URLs.
    let html_path = dir.join("sample.html");
    let pdf_path = dir.join("report.pdf");
    std::fs::write(&html_path, b"<html></html>").unwrap();
    std::fs::write(&pdf_path, b"%PDF-1.4").unwrap();
    let html_url = resolve_dropped_path_to_url(&html_path).expect("local html resolves");
    assert!(html_url.starts_with("file:///"));
    assert!(html_url.ends_with("sample.html"));
    let pdf_url = resolve_dropped_path_to_url(&pdf_path).expect("local pdf resolves");
    assert!(pdf_url.starts_with("file:///"));
    assert!(pdf_url.ends_with("report.pdf"));

    // Valid .url shortcut INI resolves to http/https target.
    let good_url = dir.join("site.URL");
    std::fs::write(
        &good_url,
        b"[DEFAULT]\r\nBASEURL=https://ignored.example/\r\n[InternetShortcut]\r\nURL=https://example.com/docs\r\n",
    )
    .unwrap();
    assert_eq!(
        resolve_dropped_path_to_url(&good_url).as_deref(),
        Some("https://example.com/docs")
    );

    // Unsafe schemes inside .url shortcuts must be rejected.
    let js_url = dir.join("xss.url");
    std::fs::write(&js_url, b"[InternetShortcut]\r\nURL=javascript:alert(1)\r\n").unwrap();
    assert_eq!(resolve_dropped_path_to_url(&js_url), None);

    let file_url = dir.join("local.url");
    std::fs::write(
        &file_url,
        b"[InternetShortcut]\r\nURL=file:///C:/Windows/win.ini\r\n",
    )
    .unwrap();
    assert_eq!(resolve_dropped_path_to_url(&file_url), None);

    let no_section = dir.join("nosec.url");
    std::fs::write(&no_section, b"URL=https://example.com/\r\n").unwrap();
    assert_eq!(resolve_dropped_path_to_url(&no_section), None);

    // UTF-8 BOM `.url` file resolves cleanly.
    let utf8_bom_url = dir.join("utf8_bom.url");
    let mut utf8_bytes = vec![0xEF, 0xBB, 0xBF];
    utf8_bytes.extend_from_slice(b"[InternetShortcut]\r\nURL=https://bom.example/utf8\r\n");
    std::fs::write(&utf8_bom_url, &utf8_bytes).unwrap();
    assert_eq!(
        resolve_dropped_path_to_url(&utf8_bom_url).as_deref(),
        Some("https://bom.example/utf8")
    );

    // UTF-16LE BOM `.url` file resolves cleanly.
    let utf16_bom_url = dir.join("utf16_bom.url");
    let mut utf16_bytes = vec![0xFF, 0xFE];
    for unit in "[InternetShortcut]\r\nURL=https://bom.example/utf16\r\n".encode_utf16() {
        utf16_bytes.extend_from_slice(&unit.to_le_bytes());
    }
    std::fs::write(&utf16_bom_url, &utf16_bytes).unwrap();
    assert_eq!(
        resolve_dropped_path_to_url(&utf16_bom_url).as_deref(),
        Some("https://bom.example/utf16")
    );

    // Directory masquerading with `.url` extension is rejected by regular-file check.
    let dir_url = dir.join("fake.url");
    std::fs::create_dir_all(&dir_url).unwrap();
    assert_eq!(resolve_dropped_path_to_url(&dir_url), None);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn jump_history_redirect_preserves_forward_and_back_navigation() {
    // A -> B -> C, jump to B (index 1), B redirects to B2 -> forward C preserved, then Back -> A.
    let mut hist = NavHistory::new("https://a.example/");
    hist.push_url("https://b.example/");
    hist.push_url("https://c.example/");
    assert_eq!(hist.index, 2);

    assert_eq!(hist.jump_to(1), Some("https://b.example/"));
    assert_eq!(hist.index, 1);

    // Initial UrlChanged for jumped URL updates slot 1 in place.
    apply_history_url_change(&mut hist, "https://b.example/", None, Some(1));
    assert_eq!(hist.index, 1);
    assert_eq!(hist.entries.len(), 3);
    assert!(hist.can_go_forward());

    // Server redirect during the jump updates slot 1 in place without truncating C!
    apply_history_url_change(&mut hist, "https://b.example/redirected", None, Some(1));
    assert_eq!(hist.index, 1);
    assert_eq!(hist.entries.len(), 3);
    assert_eq!(hist.current(), "https://b.example/redirected");
    assert!(hist.can_go_forward());
    assert_eq!(hist.entries[2], "https://c.example/");

    // Now step Back (desynced path sets pending_jump_idx = 0) -> lands on A, Forward still has B2 & C.
    assert_eq!(hist.go_back(), Some("https://a.example/"));
    assert_eq!(hist.index, 0);
    apply_history_url_change(&mut hist, "https://a.example/", None, Some(0));
    assert_eq!(hist.index, 0);
    assert_eq!(hist.entries.len(), 3);
    assert_eq!(hist.current(), "https://a.example/");
    assert_eq!(hist.go_forward(), Some("https://b.example/redirected"));
    assert_eq!(hist.go_forward(), Some("https://c.example/"));
}

#[test]
fn popover_escape_passthrough_and_paused_indeterminate_download_anim_guards() {
    // Popover targets receive VK_ESCAPE directly; non-popover or other actions do not.
    assert!(should_let_popover_handle_key(BrowserAction::Escape, true));
    assert!(!should_let_popover_handle_key(BrowserAction::Escape, false));
    assert!(!should_let_popover_handle_key(BrowserAction::NewTab, true));

    // Paused indeterminate downloads must stop TIMER_ID_ANIM.
    #[cfg(windows)]
    {
        use super::app_core::compute_indeterminate_download_anim;
        assert!(!compute_indeterminate_download_anim(&[]));
        assert!(compute_indeterminate_download_anim(&[(true, "in_progress", 512, None)]));
        assert!(!compute_indeterminate_download_anim(&[(true, "paused", 512, None)]));
        assert!(!compute_indeterminate_download_anim(&[(true, "in_progress", 50, Some(100))]));
        assert!(!compute_indeterminate_download_anim(&[
            (true, "paused", 50, Some(100)),
            (true, "in_progress", 512, None),
        ]));

        // Non-character navigation keys never produce a Ctrl+Alt character under any layout.
        assert!(!super::win32_helpers::ctrl_alt_produces_char(u32::from(VK_LEFT)));
        assert!(!super::win32_helpers::ctrl_alt_produces_char(u32::from(VK_RIGHT)));
    }
}

#[cfg(windows)]
#[test]
fn wave3_command_palette_parity_includes_workspaces_all_themes_and_core_commands() {
    use super::app_popups::build_palette_parity_entries;
    use crate::theme::{all_themes, ThemeId};
    use crate::ui::popups::PopupAction;

    let workspaces = vec![
        (1, "Genel".to_string(), 3),
        (2, "Video / Flow".to_string(), 2),
        (3, "Oyun".to_string(), 1),
    ];
    let all = build_palette_parity_entries(&workspaces, ThemeId::SunsetGlass, "");

    assert!(all.iter().any(|e| {
        e.title == "Bölünmüş Görünüm"
            && e.badge.as_deref() == Some("Ctrl+Shift+S")
            && e.action == PopupAction::ToggleSplitView
    }));
    assert!(all.iter().any(|e| {
        e.title == "Kenar Çubuğunu Aç/Kapat"
            && e.badge.as_deref() == Some("Alt+S")
            && e.action == PopupAction::ToggleSidebar
    }));
    assert!(all.iter().any(|e| {
        e.title == "Oyun / Akış Modu"
            && e.badge.as_deref() == Some("Ctrl+Alt+G")
            && e.action == PopupAction::ToggleGameFlowMode
    }));
    assert!(all.iter().any(|e| {
        e.title == "Tarama Verilerini Temizle"
            && e.badge.as_deref() == Some("Ctrl+Shift+Del")
            && e.action == PopupAction::ClearBrowsingData
    }));

    for (ws_id, ws_name, _) in &workspaces {
        assert!(all.iter().any(|e| {
            e.title == format!("Çalışma Alanı: {ws_name}")
                && e.action == PopupAction::SwitchWorkspace(*ws_id)
        }));
    }

    for theme in all_themes() {
        assert!(all.iter().any(|e| {
            e.title == format!("Tema: {}", theme.name)
                && e.action == PopupAction::SelectTheme(theme.id)
        }));
    }

    // Query filtering narrows cleanly (including Turkish case folding).
    let theme_filtered = build_palette_parity_entries(&workspaces, ThemeId::SwissInk, "tema");
    assert_eq!(theme_filtered.len(), all_themes().len());
    let clear_filtered =
        build_palette_parity_entries(&workspaces, ThemeId::SwissInk, "temizle");
    assert!(clear_filtered
        .iter()
        .any(|e| e.action == PopupAction::ClearBrowsingData));
}

#[test]
fn wave2_shortcuts_cover_copy_clean_url_autofill_picker_and_shortcuts_guide() {
    assert_eq!(
        shortcut_to_action(VK_C, true, true, false),
        Some(BrowserAction::CopyCleanUrl)
    );
    assert_eq!(
        shortcut_to_action(VK_L, true, true, false),
        Some(BrowserAction::OpenPasswordAutofill)
    );
    assert_eq!(
        shortcut_to_action_with_char(0xBF, true, false, false, false, Some('/')),
        Some(BrowserAction::OpenShortcuts)
    );
    assert_eq!(
        shortcut_to_action_with_char(0xBF, true, true, false, false, Some('?')),
        Some(BrowserAction::OpenShortcuts)
    );
    assert_eq!(
        shortcut_to_action(VK_DIVIDE, true, false, false),
        Some(BrowserAction::OpenShortcuts)
    );
    assert_eq!(
        shortcut_to_action_with_char(0xBF, true, false, false, true, Some('/')),
        None
    );
    assert!(!SHORTCUT_REFERENCE.is_empty());
    assert!(SHORTCUT_REFERENCE.iter().any(|(_, _, k)| *k == "Ctrl+/"));
    assert!(SHORTCUT_REFERENCE.iter().any(|(_, _, k)| *k == "Ctrl+Shift+C"));
    assert!(SHORTCUT_REFERENCE.iter().any(|(_, _, k)| *k == "Ctrl+Shift+L"));
    assert!(SHORTCUT_REFERENCE.iter().any(|(_, _, k)| *k == "Ctrl+Shift+V"));
}

#[test]
fn wave3_shortcuts_session_tab_groups_and_bookmark_drag_drop_targets() {
    use crate::session::{BrowserSession, TabGroupColor};
    use crate::storage::BrowserDb;
    use crate::ui::{build_bookmark_bar_slots, BookmarkBarSlot};

    // 1. Wave 3 shortcuts: Ctrl+Shift+A (OpenTabSearch) and Alt+R (ToggleReaderMode).
    assert_eq!(
        shortcut_to_action(VK_A, true, true, false),
        Some(BrowserAction::OpenTabSearch)
    );
    assert_eq!(
        shortcut_to_action(VK_R, false, false, true),
        Some(BrowserAction::ToggleReaderMode)
    );
    assert!(SHORTCUT_REFERENCE.iter().any(|(_, _, k)| *k == "Ctrl+Shift+A"));
    assert!(SHORTCUT_REFERENCE.iter().any(|(_, _, k)| *k == "Alt+R"));

    // 2. Session tab groups: collapse + auto-uncollapse on activate_tab + ungroup + duplicates + reopen by index.
    let mut session = BrowserSession::new_default(1_000);
    let t1 = session.focused_tab_id();
    let t2 = session.open_tab("https://example.com/page", 2_000);
    let t3 = session.open_tab("https://example.com/page", 3_000);
    let t4 = session.open_tab("https://rust-lang.org", 4_000);

    let gid = session
        .create_tab_group(t2, "PR #42".to_string(), TabGroupColor::Cyan)
        .expect("group created");
    assert!(session.set_tab_group(t3, Some(gid)));
    assert_eq!(session.toggle_group_collapsed(gid), Some(true));
    assert!(session.group_by_id(gid).is_some_and(|g| g.collapsed));

    // Activating a tab inside a collapsed group automatically uncollapses it.
    assert!(session.activate_tab(t2, 5_000));
    assert!(session.group_by_id(gid).is_some_and(|g| !g.collapsed));

    // Duplicate detection identifies duplicate URLs while preserving one copy.
    let dupes = session.find_duplicate_tab_ids();
    assert_eq!(dupes.len(), 1);
    assert!(dupes[0] == t2 || dupes[0] == t3);

    // Ungroup clears group membership and removes the group.
    assert_eq!(session.ungroup_tab_group(gid), 2);
    assert!(session.group_by_id(gid).is_none());

    // Closing tabs populates closed_tabs and reopen_closed_tab_at_with_candidates reopens specific entry.
    let _ = session.close_tab(t4, 6_000);
    let _ = session.close_tab(t3, 7_000);
    assert!(session.closed_tabs().len() >= 2);
    let reopened = session.reopen_closed_tab_at_with_candidates(1, 8_000);
    assert!(reopened.is_some());
    assert_ne!(t1, t4);

    // 3. UX #12 Bookmarks bar drag-into-folder & tab-to-bar drop persistence + folder slot detection.
    let db = BrowserDb::open_in_memory().expect("in-memory db");
    db.add_bookmark_in_group("https://docs.rs", "Docs.rs", "Genel", 1_000)
        .expect("add root bookmark");
    db.add_bookmark_in_group("https://github.com/rust-lang", "Rust GitHub", "Geliştirme", 2_000)
        .expect("add folder bookmark");
    let slots = build_bookmark_bar_slots(&db.list_bookmarks().expect("list"));
    assert!(slots.iter().any(|s| matches!(
        s,
        BookmarkBarSlot::Folder { group_name, items } if group_name == "Geliştirme" && items.len() == 1
    )));

    // Dropping root bookmark onto "Geliştirme" moves it into the folder.
    db.update_bookmark_group("https://docs.rs", "Geliştirme")
        .expect("move bookmark into folder");
    let slots_after = build_bookmark_bar_slots(&db.list_bookmarks().expect("list"));
    assert!(slots_after.iter().any(|s| matches!(
        s,
        BookmarkBarSlot::Folder { group_name, items } if group_name == "Geliştirme" && items.len() == 2
    )));
}

#[test]
fn wave3b_should_detach_tab_drag_and_session_total_tab_count() {
    use crate::config::TabBarPosition;
    use crate::session::BrowserSession;
    use crate::ui::layout::Rect;

    let rail = Rect::new(0, 42, 220, 678);
    let top_bar = Rect::new(0, 36, 1280, 42);

    // Left tab bar: inside strip and slightly outside (< 52px) stays attached.
    assert!(!should_detach_tab_drag(100, 120, 1280, 720, TabBarPosition::Left, rail, top_bar, 1.0));
    assert!(!should_detach_tab_drag(220 + 51, 120, 1280, 720, TabBarPosition::Left, rail, top_bar, 1.0));
    // Pulled perpendicularly >= 52px to the right of rail triggers detach.
    assert!(should_detach_tab_drag(220 + 52, 120, 1280, 720, TabBarPosition::Left, rail, top_bar, 1.0));
    assert!(should_detach_tab_drag(400, 200, 1280, 720, TabBarPosition::Left, rail, top_bar, 1.0));

    // Top tab bar: inside top strip / URL bar / bookmarks bar (< 52px below top_bar) stays attached.
    assert!(!should_detach_tab_drag(300, 20, 1280, 720, TabBarPosition::Top, Rect::ZERO, top_bar, 1.0));
    assert!(!should_detach_tab_drag(300, 78 + 51, 1280, 720, TabBarPosition::Top, Rect::ZERO, top_bar, 1.0));
    // Pulled perpendicularly >= 52px below top_bar triggers detach.
    assert!(should_detach_tab_drag(300, 78 + 52, 1280, 720, TabBarPosition::Top, Rect::ZERO, top_bar, 1.0));
    assert!(should_detach_tab_drag(300, 220, 1280, 720, TabBarPosition::Top, Rect::ZERO, top_bar, 1.0));

    // High-DPI (1.5x -> threshold 78px): 77px stays attached, 78px detaches.
    assert!(!should_detach_tab_drag(220 + 77, 120, 1280, 720, TabBarPosition::Left, rail, top_bar, 1.5));
    assert!(should_detach_tab_drag(220 + 78, 120, 1280, 720, TabBarPosition::Left, rail, top_bar, 1.5));
    assert!(!should_detach_tab_drag(300, 78 + 77, 1280, 720, TabBarPosition::Top, Rect::ZERO, top_bar, 1.5));
    assert!(should_detach_tab_drag(300, 78 + 78, 1280, 720, TabBarPosition::Top, Rect::ZERO, top_bar, 1.5));

    // Leaving client bounds (> 8px past any edge) always triggers detach.
    assert!(!should_detach_tab_drag(-8, 100, 1280, 720, TabBarPosition::Left, rail, top_bar, 1.0));
    assert!(should_detach_tab_drag(-9, 100, 1280, 720, TabBarPosition::Left, rail, top_bar, 1.0));
    assert!(should_detach_tab_drag(100, -9, 1280, 720, TabBarPosition::Top, Rect::ZERO, top_bar, 1.0));
    assert!(should_detach_tab_drag(1289, 20, 1280, 720, TabBarPosition::Top, Rect::ZERO, top_bar, 1.0));
    assert!(should_detach_tab_drag(100, 729, 1280, 720, TabBarPosition::Left, rail, top_bar, 1.0));

    // Session total_tab_count sums across all workspaces.
    let mut session = BrowserSession::new_default(1000);
    let initial = session.total_tab_count();
    assert_eq!(initial, session.workspaces().len());
    session.open_tab("https://example.com".to_string(), 1001);
    assert_eq!(session.total_tab_count(), initial + 1);
}

#[test]
fn turkish_and_oem2_shortcuts_trigger_open_shortcuts() {
    // Turkish Q: Ctrl+Shift+7 resolves via ToUnicodeEx(shift=true) to '/'.
    assert_eq!(
        shortcut_to_action_with_char(0x37, true, true, false, false, Some('/')),
        Some(BrowserAction::OpenShortcuts)
    );
    // Turkish Q: Ctrl+Shift+* resolves to '?'.
    assert_eq!(
        shortcut_to_action_with_char(0xDF, true, true, false, false, Some('?')),
        Some(BrowserAction::OpenShortcuts)
    );
    // Layout-independent fallback: Ctrl+VK_OEM_2 (0xBF) without mapped_char.
    assert_eq!(
        shortcut_to_action_with_char(VK_OEM_2, true, false, false, false, None),
        Some(BrowserAction::OpenShortcuts)
    );
    // AltGr still suppresses shortcuts even when mapped_char is '/'.
    assert_eq!(
        shortcut_to_action_with_char(0x37, true, true, true, true, Some('/')),
        None
    );
}

#[cfg(windows)]
#[test]
fn preserved_password_meta_search_suggestions_and_secondary_exit_guards() {
    use crate::config::SearchEngine;
    use crate::passwords::SavedPasswordRecord;
    use crate::storage::BrowserDb;
    use super::app_popups::{resolve_preserved_password_meta, resolve_search_suggestion_endpoint};
    use super::wnd_proc::should_clear_history_on_exit;

    // 1. Preserve custom site_name & note on password update; fall back to host when site_name blank.
    let existing = SavedPasswordRecord {
        id: 7,
        site_name: "GitHub Work".to_string(),
        url: "https://github.com/login".to_string(),
        host: "github.com".to_string(),
        username: "dev@company.com".to_string(),
        password_blob: Vec::new(),
        note: "2FA backup on YubiKey".to_string(),
        updated_at: 1000,
    };
    let (site, note) = resolve_preserved_password_meta(Some(&existing), "github.com");
    assert_eq!(site, "GitHub Work");
    assert_eq!(note, "2FA backup on YubiKey");

    let blank_site = SavedPasswordRecord {
        site_name: "   ".to_string(),
        note: "keep me".to_string(),
        ..existing
    };
    let (site2, note2) = resolve_preserved_password_meta(Some(&blank_site), "github.com");
    assert_eq!(site2, "github.com");
    assert_eq!(note2, "keep me");

    let (site3, note3) = resolve_preserved_password_meta(None, "example.com");
    assert_eq!(site3, "example.com");
    assert!(note3.is_empty());

    // Roundtrip against BrowserDb::get_password_by_id + update_password_by_id.
    let db = BrowserDb::open_in_memory().expect("in-memory db");
    let row_id = db
        .upsert_single_password(
            "My Bank",
            "https://bank.example/login",
            "alice",
            "old-secret-123",
            "PIN hint: none",
            1_000,
        )
        .expect("insert password");
    let fetched = db.get_password_by_id(row_id).expect("fetch by id");
    let (kept_site, kept_note) =
        resolve_preserved_password_meta(fetched.as_ref(), "bank.example");
    db.update_password_by_id(
        row_id,
        &kept_site,
        "https://bank.example/signin",
        "alice",
        Some("new-secret-456"),
        &kept_note,
        2_000,
    )
    .expect("update password");
    let after = db
        .get_password_by_id(row_id)
        .expect("refetch")
        .expect("row exists");
    assert_eq!(after.site_name, "My Bank");
    assert_eq!(after.note, "PIN hint: none");

    // 2. Search suggestion endpoint respects engine and never leaks custom/Brave queries to Google.
    assert!(resolve_search_suggestion_endpoint(SearchEngine::Google, None, "rust lang")
        .is_some_and(|u| u.starts_with("https://suggestqueries.google.com/complete/search")));
    assert!(resolve_search_suggestion_endpoint(SearchEngine::DuckDuckGo, None, "rust lang")
        .is_some_and(|u| u.starts_with("https://duckduckgo.com/ac/")));
    assert!(resolve_search_suggestion_endpoint(SearchEngine::Bing, None, "rust lang")
        .is_some_and(|u| u.starts_with("https://api.bing.com/osjson.aspx?query=")));
    assert_eq!(
        resolve_search_suggestion_endpoint(SearchEngine::Brave, None, "rust lang"),
        None
    );
    assert_eq!(
        resolve_search_suggestion_endpoint(
            SearchEngine::Google,
            Some("https://kagi.com/search?q={query}"),
            "secret query"
        ),
        None
    );

    // 3. Secondary, private, & closing-after-merge windows must never trigger clear_history_on_exit wipe.
    assert!(should_clear_history_on_exit(false, false, true, false));
    assert!(!should_clear_history_on_exit(false, false, false, false));
    assert!(!should_clear_history_on_exit(false, true, true, false));
    assert!(!should_clear_history_on_exit(true, false, true, false));
    assert!(!should_clear_history_on_exit(true, true, true, false));
    assert!(!should_clear_history_on_exit(false, false, true, true));
}

#[test]
fn v0101_copydata_guard_detach_secondary_and_spa_history_dedup() {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use crate::single_instance::LaunchArgs;
    use crate::storage::BrowserDb;
    use super::app_core::record_history_visit_with_db;
    use super::wnd_proc::{can_accept_copydata, is_secondary_launch};

    // 1. WM_COPYDATA guard rejects dying/modal/updating/closing-after-merge windows.
    assert!(can_accept_copydata(false, 0, false, false));
    assert!(!can_accept_copydata(true, 0, false, false));
    assert!(!can_accept_copydata(false, 1, false, false));
    assert!(!can_accept_copydata(false, 0, true, false));
    assert!(!can_accept_copydata(false, 0, false, true));

    // 2. --detach-tab-file implies is_secondary_window even without --new-window.
    let base_args = LaunchArgs::default();
    assert!(!is_secondary_launch(&base_args));
    let new_win_args = LaunchArgs {
        force_new_window: true,
        ..LaunchArgs::default()
    };
    assert!(is_secondary_launch(&new_win_args));
    let detach_args = LaunchArgs {
        detach_tab_file: Some(PathBuf::from("anvil-detach-1-1.json")),
        ..LaunchArgs::default()
    };
    assert!(is_secondary_launch(&detach_args));

    // 3. SPA UrlChanged + NavigationCompleted history deduplication & title update.
    let db = BrowserDb::open_in_memory().expect("in-memory db");
    let mut last_rec: HashMap<crate::session::TabId, (String, u64)> = HashMap::new();

    // Internal pages are never recorded.
    record_history_visit_with_db(&mut last_rec, &db, 1, "anvil://home", "Yeni Sekme", 1_000);
    assert!(db.search_history("", 10).unwrap().is_empty());

    // First SPA pushState UrlChanged records visit_count = 1.
    record_history_visit_with_db(
        &mut last_rec,
        &db,
        1,
        "https://www.youtube.com/watch?v=abc123",
        "",
        10_000,
    );
    // NavigationCompleted 800ms later for same URL (or same base + #hash) refreshes title without bumping count.
    record_history_visit_with_db(
        &mut last_rec,
        &db,
        1,
        "https://www.youtube.com/watch?v=abc123",
        "Rust Conf Keynote",
        10_800,
    );
    record_history_visit_with_db(
        &mut last_rec,
        &db,
        1,
        "https://www.youtube.com/watch?v=abc123#t=30",
        "Rust Conf Keynote",
        11_200,
    );
    let rows = db.search_history("", 10).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Rust Conf Keynote");
    assert_eq!(rows[0].visit_count, 1);

    // Navigating to a second SPA route on the same tab records immediately even within 5s.
    record_history_visit_with_db(
        &mut last_rec,
        &db,
        1,
        "https://www.youtube.com/watch?v=xyz789",
        "Next Video",
        12_000,
    );
    assert_eq!(db.search_history("", 10).unwrap().len(), 2);

    // Revisiting the same URL after > 5s increments visit_count.
    record_history_visit_with_db(
        &mut last_rec,
        &db,
        1,
        "https://www.youtube.com/watch?v=xyz789",
        "Next Video",
        20_000,
    );
    let updated = db.search_history("Next Video", 10).unwrap();
    assert_eq!(updated.len(), 1);
    assert_eq!(updated[0].visit_count, 2);
}

#[test]
fn v0103_set_gpu_acceleration_message_allowed_only_on_settings_route() {
    use super::internal_bridge::is_message_allowed_for_route;
    use crate::config::{
        GpuAccelerationMode, DOWNLOADS_PAGE_URL, HISTORY_PAGE_URL, HOME_PAGE_URL,
        PASSWORDS_PAGE_URL, SETTINGS_PAGE_URL,
    };
    use crate::internal_pages::InternalPageMessage;

    let msg = InternalPageMessage::SetGpuAcceleration {
        mode: GpuAccelerationMode::Software,
    };
    assert!(is_message_allowed_for_route(SETTINGS_PAGE_URL, &msg));
    for forbidden in [
        HOME_PAGE_URL,
        HISTORY_PAGE_URL,
        PASSWORDS_PAGE_URL,
        DOWNLOADS_PAGE_URL,
    ] {
        assert!(
            !is_message_allowed_for_route(forbidden, &msg),
            "SetGpuAcceleration must be rejected on {forbidden}"
        );
    }
}

#[test]
fn v0104_minimized_wm_size_detection_covers_size_minimized_iconic_and_zero_dims() {
    use super::wnd_proc::{is_ignored_wm_size, is_minimized_wm_size};
    use windows::Win32::UI::WindowsAndMessaging::{
        SIZE_MAXHIDE, SIZE_MAXIMIZED, SIZE_MAXSHOW, SIZE_MINIMIZED, SIZE_RESTORED,
    };

    // WS_POPUP broadcast messages from other windows maximizing/restoring arrive with (0, 0)
    // and MUST be ignored (never treated as minimizing AnvilBrowser).
    assert!(is_ignored_wm_size(SIZE_MAXHIDE));
    assert!(is_ignored_wm_size(SIZE_MAXSHOW));
    assert!(!is_ignored_wm_size(SIZE_MINIMIZED));
    assert!(!is_ignored_wm_size(SIZE_RESTORED));
    assert!(!is_ignored_wm_size(SIZE_MAXIMIZED));
    assert!(!is_minimized_wm_size(SIZE_MAXHIDE, false, 0, 0));
    assert!(!is_minimized_wm_size(SIZE_MAXSHOW, false, 0, 0));

    assert!(is_minimized_wm_size(SIZE_MINIMIZED, true, 0, 0));
    assert!(is_minimized_wm_size(SIZE_MINIMIZED, false, 1280, 800));
    assert!(is_minimized_wm_size(SIZE_RESTORED, true, 1280, 800));
    assert!(is_minimized_wm_size(SIZE_RESTORED, false, 0, 800));
    assert!(is_minimized_wm_size(SIZE_RESTORED, false, 1280, 0));
    assert!(is_minimized_wm_size(SIZE_RESTORED, false, -1, 800));
    assert!(!is_minimized_wm_size(SIZE_RESTORED, false, 1280, 800));
    assert!(!is_minimized_wm_size(SIZE_MAXIMIZED, false, 1920, 1040));
}
