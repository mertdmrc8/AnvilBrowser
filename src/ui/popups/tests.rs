use std::collections::HashSet;

use super::layout::build_popover_regions_with_scroll;
use super::*;
use crate::theme::{all_themes, theme_by_id, Color};

fn sample_popover_data() -> PopoverData {
    PopoverData {
        is_private: false,
        current_url: "https://example.com/article".to_string(),
        current_origin: "https://example.com".to_string(),
        current_domain: "example.com".to_string(),
        current_tls_valid: Some(true),
        current_is_insecure_http: false,
        current_zoom_percent: 100,
        current_tab_blocked: 12,
        total_blocked: 84,
        adblock_enabled: true,
        adblock_paused_on_site: false,
        adblock_refresh_status: None,
        adblock_refreshing: false,
        update_status_text: "Güncel sürümü kullanıyorsunuz".to_string(),
        update_available_version: None,
        update_missing_sha256: false,
        update_busy: false,
        update_restart_ready: false,
        is_bookmarked: false,
        ram_mb: 152,
        ram_breakdown: crate::memory::RamBreakdown {
            total_mb: 152,
            main_mb: 34,
            webview_mb: 118,
            process_count: 6,
        },
        ram_tabs: vec![
            RamTabEntry {
                id: 10,
                title: "Rust Docs".to_string(),
                domain: "doc.rust-lang.org".to_string(),
                is_sleeping: false,
                is_protected: false,
            },
            RamTabEntry {
                id: 11,
                title: "Uyuyan Haber".to_string(),
                domain: "news.example.com".to_string(),
                is_sleeping: true,
                is_protected: false,
            },
        ],
        active_tab_count: 1,
        live_bg_tab_count: 2,
        sleeping_tab_count: 5,
        settings: Settings::default(),
        focused_tab_id: 7,
        focused_tab_pinned: false,
        target_tab_id: Some(7),
        target_tab_pinned: false,
        target_tab_bookmarked: false,
        target_tab_bookmarkable: true,
        target_muted: false,
        target_tab_can_sleep: true,
        target_tab_is_visible: false,
        target_tab_can_split: true,
        can_detach_to_window: true,
        can_merge_to_other_window: false,
        target_has_right_tabs: true,
        target_has_other_tabs: true,
        can_reopen_closed: true,
        target_is_focused: true,
        command_palette_items: vec![
            CommandEntry {
                icon: IconId::Plus,
                title: "Yeni Sekme".to_string(),
                subtitle: "Yeni sekme aç".to_string(),
                badge: Some("Ctrl+T".to_string()),
                action: PopupAction::Navigate(crate::config::HOME_PAGE_URL.to_string()),
            },
            CommandEntry {
                icon: IconId::Settings,
                title: "Ayarlar".to_string(),
                subtitle: "anvil://settings".to_string(),
                badge: Some("Ctrl+,".to_string()),
                action: PopupAction::Navigate(crate::config::SETTINGS_PAGE_URL.to_string()),
            },
        ],
        command_palette_query: String::new(),
        tab_search_open: Vec::new(),
        tab_search_closed: Vec::new(),
        media_hub_items: Vec::new(),
        target_tab_group_id: None,
        active_workspace_groups: Vec::new(),
        active_workspace_id: 1,
        workspaces: vec![
            (1, "Genel".to_string(), "GN".to_string()),
            (2, "Video / Flow".to_string(), "VF".to_string()),
            (3, "Oyun".to_string(), "OY".to_string()),
        ],
        bookmarks: vec![Bookmark {
            id: 1,
            url: "https://rust-lang.org/".to_string(),
            title: "Rust".to_string(),
            group_name: "Genel".to_string(),
            created_ms: 1000,
        }],
        history: vec![HistoryEntry {
            id: 1,
            url: "https://example.com/".to_string(),
            title: "Example".to_string(),
            visit_count: 3,
            last_visited_ms: 2000,
        }],
        downloads: vec![DownloadEntry {
            id: 1,
            url: "https://example.com/file.zip".to_string(),
            filename: "file.zip".to_string(),
            dest_path: "C:\\Downloads\\file.zip".to_string(),
            status: "completed".to_string(),
            created_ms: 3000,
            bytes_received: 1_048_576,
            total_bytes: Some(1_048_576),
        }],
        autocomplete_items: vec![
            AutocompleteEntry {
                kind_label: "Sekme".to_string(),
                title: "Example Tab".to_string(),
                url: "https://example.com/".to_string(),
                tab_id: Some(2),
                custom_action: None,
            },
            AutocompleteEntry {
                kind_label: "Yer İmi".to_string(),
                title: "Rust".to_string(),
                url: "https://rust-lang.org/".to_string(),
                tab_id: None,
                custom_action: None,
            },
        ],
        matching_passwords: vec![PasswordSummary {
            id: 101,
            site_name: "Example".to_string(),
            host: "example.com".to_string(),
            username: "ali@example.com".to_string(),
        }],
        saved_passwords: vec![PasswordSummary {
            id: 101,
            site_name: "Example".to_string(),
            host: "example.com".to_string(),
            username: "ali@example.com".to_string(),
        }],
        saved_password_count: 1,
        confirm_clear_passwords: false,
        password_import_status: None,
        privacy_status: None,
    }
}

fn collect_actions_for(kind: &PopupKind, data: &PopoverData, dpi: f32) -> Vec<PopupAction> {
    let (w, h) = popover_preferred_size(kind, data, dpi);
    let (_, max_scroll, _) = build_popover_regions_with_scroll(kind, data, w, h, dpi, 0);
    let mut found = Vec::new();
    let mut offsets = vec![0];
    if max_scroll > 0 {
        offsets.push(max_scroll / 2);
        offsets.push(max_scroll);
    }
    for scroll in offsets {
        for y in (0..h).step_by(4) {
            for x in (0..w).step_by(6) {
                if let Some(action) = hit_test_popover_scrolled(kind, data, w, h, dpi, scroll, x, y) {
                    if !found.contains(&action) {
                        found.push(action);
                    }
                }
            }
        }
    }
    found
}

#[test]
fn hover_preview_rect_places_right_and_clamps_including_negative_monitor_x() {
    let primary = Rect::new(0, 0, 1920, 1080);
    let tab = Rect::new(8, 120, 200, 34);
    let placed = compute_hover_preview_rect(tab, primary, 1.0);
    assert_eq!(placed.x, tab.right() + 8);
    assert_eq!(placed.y, tab.y);
    assert_eq!(placed.w, 248);
    assert_eq!(placed.h, 174);

    let hidpi = compute_hover_preview_rect(Rect::new(12, 180, 300, 51), primary, 1.5);
    assert_eq!(hidpi.w, 372);
    assert_eq!(hidpi.h, 261);
    assert_eq!(hidpi.x, 312 + 12);

    let low_tab = Rect::new(8, 1000, 200, 34);
    let low_rect = compute_hover_preview_rect(low_tab, primary, 1.0);
    assert!(low_rect.bottom() <= primary.bottom());
    assert!(low_rect.y >= primary.y);

    let right_tab = Rect::new(1720, 200, 190, 34);
    let right_rect = compute_hover_preview_rect(right_tab, primary, 1.0);
    assert!(right_rect.right() <= primary.right());
    assert!(right_rect.x >= primary.x);

    let left_mon = Rect::new(-1920, 0, 1920, 1080);
    let left_tab = Rect::new(-1912, 150, 200, 34);
    let left_placed = compute_hover_preview_rect(left_tab, left_mon, 1.0);
    assert_eq!(left_placed.x, left_tab.right() + 8);
    assert!(left_placed.x >= left_mon.x && left_placed.right() <= left_mon.right());

    let left_edge_tab = Rect::new(-220, 990, 210, 34);
    let left_edge_placed = compute_hover_preview_rect(left_edge_tab, left_mon, 1.0);
    assert!(left_edge_placed.right() <= left_mon.right());
    assert!(left_edge_placed.x >= left_mon.x);
    assert!(left_edge_placed.bottom() <= left_mon.bottom());
}

#[test]
fn anchored_popup_rect_flips_and_clamps_within_monitor_bounds() {
    let mon = Rect::new(0, 0, 1280, 720);

    let top_anchor = Rect::new(500, 4, 58, 28);
    let below = compute_anchored_popup_rect(top_anchor, 272, 220, mon);
    assert!(below.y >= top_anchor.bottom());
    assert!(below.right() <= mon.right());
    assert!(below.bottom() <= mon.bottom());

    let bottom_anchor = Rect::new(8, 680, 200, 32);
    let above = compute_anchored_popup_rect(bottom_anchor, 352, 420, mon);
    assert!(above.y >= mon.y);
    assert!(above.bottom() <= bottom_anchor.y);
    assert!(above.x >= mon.x && above.right() <= mon.right());

    let right_anchor = Rect::new(1210, 4, 34, 28);
    let right_aligned = compute_anchored_popup_rect(right_anchor, 256, 260, mon);
    assert!(right_aligned.right() <= mon.right());
    assert!(right_aligned.x >= mon.x);

    let neg_mon = Rect::new(-1280, 0, 1280, 720);
    let neg_anchor = Rect::new(-80, 680, 60, 32);
    let neg_rect = compute_anchored_popup_rect(neg_anchor, 300, 250, neg_mon);
    assert!(neg_rect.x >= neg_mon.x && neg_rect.right() <= neg_mon.right());
    assert!(neg_rect.y >= neg_mon.y && neg_rect.bottom() <= neg_mon.bottom());
}

#[test]
fn render_hover_preview_card_handles_active_jpeg_and_sleeping_placeholder_across_themes() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "anvil_popup_preview_test_{}",
        std::process::id()
    ));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let jpg_path = tmp_dir.join("tab-1.jpg");

    let mut img = image::RgbImage::new(240, 140);
    for (x, y, px) in img.enumerate_pixels_mut() {
        *px = image::Rgb([
            ((x * 255) / 240) as u8,
            ((y * 255) / 140) as u8,
            160,
        ]);
    }
    img.save_with_format(&jpg_path, image::ImageFormat::Jpeg)
        .expect("save synthetic JPEG preview");

    let active_data = HoverPreviewData {
        tab_id: 1,
        title: "Rust Dili — Sistem Programlama".to_string(),
        domain: "rust-lang.org".to_string(),
        status_label: "Aktif".to_string(),
        is_sleeping: false,
        preview_path: Some(jpg_path),
    };
    let sleeping_data = HoverPreviewData {
        tab_id: 2,
        title: "Uyuyan Sekme — İstanbul Arşivi".to_string(),
        domain: "example.com".to_string(),
        status_label: "Uykuda · 0 MB".to_string(),
        is_sleeping: true,
        preview_path: None,
    };

    for tid in [ThemeId::SwissNocturne, ThemeId::DawnApricotGlass, ThemeId::SwissNewsprint] {
        let theme = theme_by_id(tid);
        let active_buf = render_hover_preview_card(&active_data, theme, 1.0, 248, 174);
        assert_eq!(active_buf.len(), 248 * 174 * 4);
        let sleep_buf = render_hover_preview_card(&sleeping_data, theme, 1.0, 248, 174);
        assert_eq!(sleep_buf.len(), 248 * 174 * 4);
        assert_ne!(active_buf, sleep_buf);

        for buf in [&active_buf, &sleep_buf] {
            let mut distinct = HashSet::new();
            for px in buf.as_chunks::<4>().0 {
                assert_eq!(px[3], 255, "hover card pixels must be opaque over base bg");
                distinct.insert((px[0], px[1], px[2]));
            }
            assert!(
                distinct.len() >= 10,
                "theme {:?} rendered too few colors ({})",
                tid,
                distinct.len()
            );
        }
    }

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn popover_hit_testing_covers_all_six_settings_categories_passwords_and_menus() {
    let data = sample_popover_data();

    // General category
    let gen_actions = collect_actions_for(&PopupKind::SettingsDrawer(SettingsCategory::General), &data, 1.0);
    for cat in SettingsCategory::ALL {
        assert!(gen_actions.contains(&PopupAction::SetSettingsCategory(cat)));
    }
    assert!(gen_actions.contains(&PopupAction::SetStartupBehavior(StartupBehavior::OpenHomepage)));
    assert!(gen_actions.contains(&PopupAction::SetHomepage("https://www.google.com/".to_string())));
    assert!(gen_actions.contains(&PopupAction::SetHomepageToCurrent));
    assert!(gen_actions.contains(&PopupAction::SetNewTabBehavior(NewTabBehavior::Blank)));
    assert!(gen_actions.contains(&PopupAction::SetSearchEngine(SearchEngine::Brave)));
    assert!(gen_actions.contains(&PopupAction::SetDefaultZoomPercent(125)));

    // Appearance category (all 10 themes + toggles + tab bar position)
    let app_actions = collect_actions_for(&PopupKind::SettingsDrawer(SettingsCategory::Appearance), &data, 1.0);
    for theme in all_themes() {
        assert!(
            app_actions.contains(&PopupAction::SelectTheme(theme.id)),
            "missing SelectTheme tile for {:?}",
            theme.id
        );
    }
    assert!(app_actions.contains(&PopupAction::SetTabBarPosition(TabBarPosition::Top)));
    assert!(app_actions.contains(&PopupAction::SetSidebarExpanded(true)));
    for speed in AnimationSpeed::ALL {
        assert!(
            app_actions.contains(&PopupAction::SetAnimationSpeed(speed)),
            "missing SetAnimationSpeed pill for {speed:?}"
        );
    }
    assert!(app_actions.contains(&PopupAction::ToggleShowHomeButton));
    assert!(app_actions.contains(&PopupAction::ToggleShowBookmarksBar));
    assert!(app_actions.contains(&PopupAction::ToggleShowRamPill));
    assert!(app_actions.contains(&PopupAction::ToggleShowWorkspaces));
    assert!(app_actions.contains(&PopupAction::ToggleHoverPreview));

    // Passwords category
    let pw_actions = collect_actions_for(&PopupKind::SettingsDrawer(SettingsCategory::Passwords), &data, 1.0);
    assert!(pw_actions.contains(&PopupAction::ImportPasswordsCsv));
    assert!(pw_actions.contains(&PopupAction::TogglePasswordAutosave));
    assert!(pw_actions.contains(&PopupAction::ToggleGeneralAutofill));
    assert!(pw_actions.contains(&PopupAction::DeleteSavedPassword(101)));
    assert!(pw_actions.contains(&PopupAction::ClearAllPasswords));

    // Armed two-step confirmation swaps label to confirmation prompt.
    let (unarmed_regions, _, _) = build_popover_regions_with_scroll(
        &PopupKind::SettingsDrawer(SettingsCategory::Passwords),
        &data,
        640,
        560,
        1.0,
        0,
    );
    assert!(unarmed_regions.iter().any(|r| matches!(
        &r.kind,
        RegionKind::PillButton { label, primary: false, .. } if label == "Tüm Şifreleri Sil"
    )));
    let mut armed_data = data.clone();
    armed_data.confirm_clear_passwords = true;
    let (armed_regions, _, _) = build_popover_regions_with_scroll(
        &PopupKind::SettingsDrawer(SettingsCategory::Passwords),
        &armed_data,
        640,
        560,
        1.0,
        0,
    );
    assert!(armed_regions.iter().any(|r| matches!(
        &r.kind,
        RegionKind::PillButton { label, primary: true, active: true, .. } if label == "Emin misiniz? Tekrar Tıkla"
    )));

    // Performance category
    let perf_actions = collect_actions_for(&PopupKind::SettingsDrawer(SettingsCategory::Performance), &data, 1.0);
    assert!(perf_actions.contains(&PopupAction::SetAutoSleepMinutes(2)));
    assert!(perf_actions.contains(&PopupAction::SetAutoSleepMinutes(0)));
    assert!(perf_actions.contains(&PopupAction::SetWorkspaceGraceSeconds(5)));
    assert!(perf_actions.contains(&PopupAction::SleepBackgroundTabsNow));
    assert!(perf_actions.contains(&PopupAction::AddNeverSleepDomain("example.com".to_string())));

    // Privacy category
    let priv_cat_actions = collect_actions_for(&PopupKind::SettingsDrawer(SettingsCategory::Privacy), &data, 1.0);
    assert!(priv_cat_actions.contains(&PopupAction::ToggleAdblockGlobal));
    assert!(priv_cat_actions.contains(&PopupAction::RefreshAdblockLists));
    assert!(priv_cat_actions.contains(&PopupAction::ToggleClearHistoryOnExit));
    assert!(priv_cat_actions.contains(&PopupAction::ClearHistoryNow));
    assert!(priv_cat_actions.contains(&PopupAction::ClearPreviewCacheNow));

    // Updates category
    let upd_actions = collect_actions_for(&PopupKind::SettingsDrawer(SettingsCategory::Updates), &data, 1.0);
    assert!(upd_actions.contains(&PopupAction::PickDownloadDir));
    assert!(upd_actions.contains(&PopupAction::ToggleAutoCheckUpdates));
    assert!(upd_actions.contains(&PopupAction::CheckForUpdates));

    // Passwords popover (with match & empty)
    let pop_pw = collect_actions_for(&PopupKind::PasswordsPopover, &data, 1.0);
    assert!(pop_pw.contains(&PopupAction::AutofillPassword(101)));
    assert!(pop_pw.contains(&PopupAction::CopyPassword(101)));
    let mut empty_pw_data = data.clone();
    empty_pw_data.matching_passwords.clear();
    let pop_pw_empty = collect_actions_for(&PopupKind::PasswordsPopover, &empty_pw_data, 1.0);
    assert!(pop_pw_empty.contains(&PopupAction::ImportPasswordsCsv));

    let shield_actions = collect_actions_for(&PopupKind::ShieldMenu, &data, 1.0);
    assert!(shield_actions.contains(&PopupAction::ToggleAdblockSite("example.com".to_string())));
    assert!(shield_actions.contains(&PopupAction::ToggleAdblockGlobal));

    let ram_actions = collect_actions_for(&PopupKind::RamMenu, &data, 1.0);
    assert!(ram_actions.contains(&PopupAction::SleepAllInactive));

    let ctx_actions = collect_actions_for(&PopupKind::TabContextMenu(7), &data, 1.0);
    assert!(ctx_actions.contains(&PopupAction::ToggleMuteTab(7)));
    assert!(ctx_actions.contains(&PopupAction::ReloadTab(7)));
    assert!(ctx_actions.contains(&PopupAction::CopyTabUrl(7)));
    assert!(ctx_actions.contains(&PopupAction::BookmarkTab(7)));
    assert!(ctx_actions.contains(&PopupAction::TogglePinTab(7)));
    assert!(ctx_actions.contains(&PopupAction::SleepTabNow(7)));
    assert!(ctx_actions.contains(&PopupAction::OpenTabInSplit(7)));
    assert!(ctx_actions.contains(&PopupAction::MoveTabToNewWindow(7)));
    assert!(ctx_actions.contains(&PopupAction::MoveTabWorkspace(7, 2)));
    assert!(ctx_actions.contains(&PopupAction::MoveTabWorkspace(7, 3)));
    assert!(ctx_actions.contains(&PopupAction::DuplicateTab(7)));
    assert!(ctx_actions.contains(&PopupAction::CloseTabsToRight(7)));
    assert!(ctx_actions.contains(&PopupAction::CloseOtherTabs(7)));
    assert!(ctx_actions.contains(&PopupAction::ReopenClosedTab));
    assert!(ctx_actions.contains(&PopupAction::CloseTab(7)));

    let mut unfocused_ctx = data.clone();
    unfocused_ctx.target_is_focused = false;
    let (unfoc_regs, _, _) = build_popover_regions_with_scroll(
        &PopupKind::TabContextMenu(7),
        &unfocused_ctx,
        252,
        520,
        1.0,
        0,
    );
    assert!(unfoc_regs.iter().any(|r| matches!(
        &r.kind,
        RegionKind::MenuRow { label, shortcut, .. } if label == "Kapat" && shortcut.is_empty()
    )));

    let palette_actions = collect_actions_for(&PopupKind::CommandPalette, &data, 1.0);
    assert!(palette_actions.contains(&PopupAction::Navigate(crate::config::SETTINGS_PAGE_URL.to_string())));

    let (pw, ph) = popover_preferred_size(&PopupKind::CommandPalette, &data, 1.0);
    let pbuf = render_popover_bgra_scrolled_sel(
        &PopupKind::CommandPalette,
        &data,
        theme_by_id(ThemeId::SunsetGlass),
        1.0,
        pw as u32,
        ph as u32,
        None,
        Some(3),
        0,
    );
    assert_eq!(pbuf.len(), (pw * ph * 4) as usize);
    assert!(pbuf.as_chunks::<4>().0.iter().all(|px| px[3] == 255));

    let (fw, fh) = find_bar_size(1.0);
    let fbuf = render_find_bar_bgra_ex(
        theme_by_id(ThemeId::SunsetGlass),
        1.0,
        fw as u32,
        fh as u32,
        Some(3),
        true,
        "2/14",
    );
    assert_eq!(fbuf.len(), (fw * fh * 4) as usize);
    assert!(fbuf.as_chunks::<4>().0.iter().all(|px| px[3] == 255));

    let mut priv_data = data.clone();
    priv_data.is_private = true;
    let priv_menu = collect_actions_for(&PopupKind::MainMenu, &priv_data, 1.0);
    assert!(!priv_menu.contains(&PopupAction::ToggleBookmark));
    assert!(!priv_menu.contains(&PopupAction::ToggleShowBookmarksBar));
    assert!(!priv_menu.contains(&PopupAction::Navigate(
        crate::config::PASSWORDS_PAGE_URL.to_string()
    )));
    assert!(priv_menu.contains(&PopupAction::TogglePinTab(7)));
    assert!(priv_menu.contains(&PopupAction::TakeScreenshot));
    assert!(priv_menu.contains(&PopupAction::OpenSettings));

    let normal_menu = collect_actions_for(&PopupKind::MainMenu, &data, 1.0);
    assert!(normal_menu.contains(&PopupAction::ToggleShowBookmarksBar));
    assert!(normal_menu.contains(&PopupAction::TogglePinTab(7)));
    assert!(normal_menu.contains(&PopupAction::Navigate(
        crate::config::PASSWORDS_PAGE_URL.to_string()
    )));
    assert!(normal_menu.contains(&PopupAction::TakeScreenshot));

    let priv_perf = collect_actions_for(&PopupKind::SettingsDrawer(SettingsCategory::Performance), &priv_data, 1.0);
    assert!(
        !priv_perf.iter().any(|a| matches!(a, PopupAction::AddNeverSleepDomain(_))),
        "private mode SettingsDrawer must not emit AddNeverSleepDomain"
    );
    assert!(
        !priv_perf.iter().any(|a| matches!(a, PopupAction::RemoveNeverSleepDomain(_))),
        "private mode SettingsDrawer must not emit RemoveNeverSleepDomain"
    );

    let lib_actions =
        collect_actions_for(&PopupKind::LibraryDrawer(LibraryTab::Bookmarks), &data, 1.0);
    assert!(lib_actions.contains(&PopupAction::Navigate("https://rust-lang.org/".to_string())));
    assert!(lib_actions.contains(&PopupAction::RemoveBookmark("https://rust-lang.org/".to_string())));
    assert!(lib_actions.contains(&PopupAction::OpenLibrary(LibraryTab::History)));
    assert!(lib_actions.contains(&PopupAction::OpenLibrary(LibraryTab::Downloads)));

    let auto_actions = collect_actions_for(&PopupKind::Autocomplete, &data, 1.0);
    assert!(auto_actions.contains(&PopupAction::SwitchToTab(2)));
    assert!(auto_actions.contains(&PopupAction::Navigate("https://rust-lang.org/".to_string())));

    let frosted = theme_by_id(ThemeId::SunsetGlass);
    let (sw, sh) = popover_preferred_size(&PopupKind::SettingsDrawer(SettingsCategory::Appearance), &data, 1.0);
    let (appearance_regions, _, _) =
        build_popover_regions_with_scroll(&PopupKind::SettingsDrawer(SettingsCategory::Appearance), &data, sw, sh, 1.0, 0);
    assert!(appearance_regions.iter().any(|r| matches!(
        &r.kind,
        RegionKind::StaticLabel { text, .. } if text == "D1 · SWISS EDITORIAL"
    )));
    assert!(appearance_regions.iter().any(|r| matches!(
        &r.kind,
        RegionKind::StaticLabel { text, .. } if text == "D5 · SUNSET GLASS"
    )));
    assert_eq!(
        appearance_regions
            .iter()
            .filter(|r| matches!(r.kind, RegionKind::ThemeTile { .. }))
            .count(),
        8
    );
    let buf = render_popover_bgra(
        &PopupKind::SettingsDrawer(SettingsCategory::Appearance),
        &data,
        frosted,
        1.0,
        sw as u32,
        sh as u32,
        None,
    );
    assert_eq!(buf.len(), (sw * sh * 4) as usize);
    assert!(buf.as_chunks::<4>().0.iter().all(|px| px[3] == 255));

    // Top-tab hover preview drops below anchor, and tooltip renders cleanly.
    let top_tab = Rect::new(120, 4, 180, 30);
    let mon = Rect::new(0, 0, 1280, 720);
    let below = compute_hover_preview_rect_at(top_tab, mon, 1.0, true);
    assert!(below.y >= top_tab.bottom());
    assert!(below.right() <= mon.right());
    let (tw, th) = tooltip_preferred_size("Çalışma Alanı: Genel (3 sekme)", 1.0);
    let tip_buf = render_tooltip_bgra("Çalışma Alanı: Genel (3 sekme)", frosted, 1.0, tw as u32, th as u32);
    assert_eq!(tip_buf.len(), (tw * th * 4) as usize);
    assert!(tip_buf.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
}

#[test]
fn settings_drawer_hit_tests_check_and_install_update_actions() {
    let mut data = sample_popover_data();
    let kind = PopupKind::SettingsDrawer(SettingsCategory::Updates);
    let idle_actions = collect_actions_for(&kind, &data, 1.0);
    assert!(idle_actions.contains(&PopupAction::CheckForUpdates));
    assert!(!idle_actions.contains(&PopupAction::InstallUpdate));

    data.update_busy = true;
    let busy_actions = collect_actions_for(&kind, &data, 1.0);
    assert!(!busy_actions.contains(&PopupAction::CheckForUpdates));
    assert!(!busy_actions.contains(&PopupAction::InstallUpdate));

    data.update_busy = false;
    data.update_available_version = Some("0.2.0".to_string());
    data.update_status_text = "Yeni sürüm hazır: v0.2.0".to_string();
    let avail_actions = collect_actions_for(&kind, &data, 1.0);
    assert!(avail_actions.contains(&PopupAction::InstallUpdate));
    assert!(!avail_actions.contains(&PopupAction::CheckForUpdates));

    // Verify zero overlap across all 6 categories at scroll=0 and max_scroll.
    data.saved_passwords = (1..=14)
        .map(|i| PasswordSummary {
            id: i,
            site_name: format!("Site {i}"),
            host: format!("s{i}.example"),
            username: format!("user{i}@s{i}.example"),
        })
        .collect();
    data.saved_password_count = 14;
    for cat in SettingsCategory::ALL {
        let ck = PopupKind::SettingsDrawer(cat);
        let (w, h) = popover_preferred_size(&ck, &data, 1.0);
        assert_eq!((w, h), (SETTINGS_W_LOGICAL, SETTINGS_H_LOGICAL));
        let (regions, max_scroll, _) = build_popover_regions_with_scroll(&ck, &data, w, h, 1.0, 0);
        if cat == SettingsCategory::Passwords {
            assert!(max_scroll > 0, "Passwords with 14 rows should be scrollable");
        }
        for (i, a) in regions.iter().enumerate() {
            if a.clip.is_none() {
                assert!(
                    a.rect.x >= 0 && a.rect.y >= 0 && a.rect.right() <= w && a.rect.bottom() <= h,
                    "{cat:?} fixed region {i} {:?} overflows {w}x{h}",
                    a.rect
                );
            }
            for (j, b) in regions.iter().enumerate().skip(i + 1) {
                if a.clip != b.clip {
                    continue;
                }
                let overlap_x = a.rect.x.max(b.rect.x) < a.rect.right().min(b.rect.right());
                let overlap_y = a.rect.y.max(b.rect.y) < a.rect.bottom().min(b.rect.bottom());
                assert!(
                    !(overlap_x && overlap_y),
                    "{cat:?} regions {i} {:?} and {j} {:?} overlap",
                    a.rect,
                    b.rect
                );
            }
        }
    }
}

#[test]
fn active_pill_labels_meet_wcag_aa_contrast_across_all_eight_themes() {
    use crate::theme::contrast_ratio;

    let backdrops = [Color::hex(0x000000), Color::hex(0xFFFFFF)];
    for theme in all_themes() {
        for backdrop in backdrops {
            let base_bg = theme.bg.opaque_over(backdrop);
            let pop_bg = theme.pop_bg.opaque_over(base_bg);
            let accent_soft = theme.accent_soft.opaque_over(pop_bg);
            let accent_border = theme.accent_border.opaque_over(pop_bg);

            let soft_ratio = contrast_ratio(theme.fg, accent_soft);
            assert!(
                soft_ratio >= 4.5,
                "{} active pill fg/accent_soft over {} contrast {:.2} < 4.5",
                theme.name,
                backdrop.to_hex_rgb(),
                soft_ratio
            );
            let border_ratio = contrast_ratio(theme.fg, accent_border);
            assert!(
                border_ratio >= 4.5,
                "{} active pill fg/accent_border over {} contrast {:.2} < 4.5",
                theme.name,
                backdrop.to_hex_rgb(),
                border_ratio
            );
        }
    }
}

#[test]
fn passwords_popover_scrolls_all_eight_matches_and_status_pill_and_tooltip_dpi_work() {
    let mut data = sample_popover_data();
    data.matching_passwords = (1..=8)
        .map(|i| PasswordSummary {
            id: 200 + i,
            site_name: format!("Hesap {i}"),
            host: "example.com".to_string(),
            username: format!("user{i}@example.com"),
        })
        .collect();

    let (pw, ph) = popover_preferred_size(&PopupKind::PasswordsPopover, &data, 1.0);
    let (_, max_scroll, content_clip) =
        build_popover_regions_with_scroll(&PopupKind::PasswordsPopover, &data, pw, ph, 1.0, 0);
    assert!(content_clip.is_some(), "PasswordsPopover must define scrollable content_clip");
    assert!(max_scroll > 0, "8 matching passwords must scroll cleanly (max_scroll={max_scroll})");

    let actions = collect_actions_for(&PopupKind::PasswordsPopover, &data, 1.0);
    for i in 1..=8 {
        assert!(
            actions.contains(&PopupAction::AutofillPassword(200 + i)),
            "missing AutofillPassword for scrolled item {i}"
        );
        assert!(
            actions.contains(&PopupAction::CopyPassword(200 + i)),
            "missing CopyPassword for scrolled item {i}"
        );
    }

    // Status pill layout & render check.
    let vp = Rect::new(200, 100, 1000, 600);
    let url = "https://doc.rust-lang.org/std/collections/struct.HashMap.html";
    let (sw, sh) = status_pill_preferred_size(url, vp.w, 1.0);
    assert!((64..=460).contains(&sw));
    assert_eq!(sh, 24);
    let placed = compute_status_pill_rect(vp, sw, sh, 1.0);
    assert_eq!(placed.x, vp.x + 8);
    assert_eq!(placed.bottom(), vp.bottom() - 8);
    let buf = render_status_pill_bgra(url, theme_by_id(ThemeId::SunsetGlass), 1.0, sw as u32, sh as u32);
    assert_eq!(buf.len(), (sw * sh * 4) as usize);
    assert!(buf.as_chunks::<4>().0.iter().all(|px| px[3] == 255));

    // HiDPI tooltip threshold scaling (at 2.0x, 96px left-edge narrow icon still places right).
    let mon = Rect::new(0, 0, 2560, 1440);
    let hidpi_btn = Rect::new(100, 400, 96, 60);
    let tip = compute_tooltip_rect_dpi(hidpi_btn, 220, 56, mon, 2.0);
    assert_eq!(tip.x, hidpi_btn.right() + 12);
}

#[test]
fn bookmark_downloads_and_permission_popovers_hit_test_scroll_and_render_wcag_aa() {
    use crate::theme::contrast_ratio;

    let data = sample_popover_data();

    // 1. BookmarkPopover (with scrollable > 6 groups)
    let bm_model = BookmarkPopoverModel {
        url: "https://example.com/article".to_string(),
        title: "Örnek Makale".to_string(),
        domain: "example.com".to_string(),
        current_group: "İş".to_string(),
        groups: vec![
            "Genel".to_string(),
            "İş".to_string(),
            "Okuma".to_string(),
            "Video".to_string(),
            "Müzik".to_string(),
            "Geliştirme".to_string(),
            "Arşiv".to_string(),
        ],
        just_added: true,
        creating_folder: false,
        new_folder_name: String::new(),
    };
    let bm_kind = PopupKind::BookmarkPopover(bm_model.clone());
    let bm_actions = collect_actions_for(&bm_kind, &data, 1.0);
    assert!(bm_actions.contains(&PopupAction::SetBookmarkGroup {
        url: bm_model.url.clone(),
        group_name: "Genel".to_string(),
    }));
    assert!(bm_actions.contains(&PopupAction::SetBookmarkGroup {
        url: bm_model.url.clone(),
        group_name: "Arşiv".to_string(),
    }));
    assert!(bm_actions.contains(&PopupAction::RemoveBookmarkByUrl(bm_model.url.clone())));
    assert!(bm_actions.contains(&PopupAction::OpenHomeFromBookmark));
    assert!(bm_kind.same_slot(&PopupKind::BookmarkPopover(BookmarkPopoverModel {
        just_added: false,
        current_group: "Okuma".to_string(),
        ..bm_model.clone()
    })));
    assert!(!bm_kind.same_slot(&PopupKind::BookmarkPopover(BookmarkPopoverModel {
        url: "https://other.example/".to_string(),
        ..bm_model
    })));

    // 2. DownloadsPopover (in_progress, paused, completed existing, completed missing, interrupted + empty)
    let dl_model = DownloadsPopoverModel {
        items: vec![
            DownloadFlyoutItem {
                db_id: Some(1),
                download_id: Some(10),
                filename: "video.mp4".to_string(),
                status: "in_progress".to_string(),
                progress_percent: Some(45),
                bytes_received: 45 * 1024 * 1024,
                total_bytes: Some(100 * 1024 * 1024),
                dest_path: "C:\\Downloads\\video.mp4".to_string(),
                file_exists: false,
            },
            DownloadFlyoutItem {
                db_id: Some(2),
                download_id: Some(11),
                filename: "archive.zip".to_string(),
                status: "paused".to_string(),
                progress_percent: Some(20),
                bytes_received: 2048,
                total_bytes: Some(10240),
                dest_path: "C:\\Downloads\\archive.zip".to_string(),
                file_exists: false,
            },
            DownloadFlyoutItem {
                db_id: Some(3),
                download_id: None,
                filename: "setup.exe".to_string(),
                status: "completed".to_string(),
                progress_percent: None,
                bytes_received: 0,
                total_bytes: None,
                dest_path: "C:\\Downloads\\setup.exe".to_string(),
                file_exists: true,
            },
            DownloadFlyoutItem {
                db_id: Some(4),
                download_id: None,
                filename: "gone.pdf".to_string(),
                status: "completed".to_string(),
                progress_percent: None,
                bytes_received: 0,
                total_bytes: None,
                dest_path: "C:\\Downloads\\gone.pdf".to_string(),
                file_exists: false,
            },
        ],
        active_count: 2,
        is_private: false,
    };
    let dl_kind = PopupKind::DownloadsPopover(dl_model);
    let dl_actions = collect_actions_for(&dl_kind, &data, 1.0);
    assert!(dl_actions.contains(&PopupAction::DownloadPause {
        download_id: Some(10),
        db_id: Some(1),
    }));
    assert!(dl_actions.contains(&PopupAction::DownloadCancel {
        download_id: Some(10),
        db_id: Some(1),
    }));
    assert!(dl_actions.contains(&PopupAction::DownloadResume {
        download_id: Some(11),
        db_id: Some(2),
    }));
    assert!(dl_actions.contains(&PopupAction::DownloadOpen {
        db_id: Some(3),
        dest_path: "C:\\Downloads\\setup.exe".to_string(),
    }));
    assert!(dl_actions.contains(&PopupAction::DownloadReveal {
        db_id: Some(3),
        dest_path: "C:\\Downloads\\setup.exe".to_string(),
    }));
    assert!(!dl_actions.contains(&PopupAction::DownloadOpen {
        db_id: Some(4),
        dest_path: "C:\\Downloads\\gone.pdf".to_string(),
    }));
    assert!(dl_actions.contains(&PopupAction::OpenAllDownloads));
    assert!(dl_kind.same_slot(&PopupKind::DownloadsPopover(DownloadsPopoverModel {
        items: Vec::new(),
        active_count: 0,
        is_private: true,
    })));
    assert_eq!(format_bytes_tr(512), "512 B");
    assert_eq!(format_bytes_tr(2048), "2 KB");
    assert_eq!(format_bytes_tr(5 * 1024 * 1024), "5.0 MB");
    assert_eq!(format_bytes_tr(2 * 1024 * 1024 * 1024), "2.0 GB");

    // 3. PermissionPopover (normal vs private) + permission_label_tr
    assert_eq!(permission_label_tr("camera"), "Kamera");
    assert_eq!(permission_label_tr("microphone"), "Mikrofon");
    assert_eq!(permission_label_tr("geolocation"), "Konum");
    assert_eq!(permission_label_tr("notifications"), "Bildirimler");
    assert_eq!(permission_label_tr("clipboard_read"), "Pano Okuma");
    assert_eq!(permission_label_tr("clipboard"), "Pano Okuma");
    assert_eq!(permission_label_tr("autoplay"), "Otomatik Oynatma");
    assert_eq!(permission_label_tr("local_fonts"), "Yerel Yazı Tipleri");
    assert_eq!(permission_label_tr("window_management"), "Pencere Yönetimi");
    assert_eq!(permission_label_tr("file_read_write"), "Dosya Erişimi");
    assert_eq!(permission_label_tr("unknown_perm"), "Site İzni");

    let perm_normal = PopupKind::PermissionPopover(PermissionPopoverModel {
        request_id: 42,
        origin: "https://meet.example.com".to_string(),
        permission: "camera".to_string(),
        permission_label: "Kamera".to_string(),
        is_private: false,
    });
    let perm_actions = collect_actions_for(&perm_normal, &data, 1.0);
    assert!(perm_actions.contains(&PopupAction::ResolvePermission {
        request_id: 42,
        allow: true,
        remember: true,
    }));
    assert!(perm_actions.contains(&PopupAction::ResolvePermission {
        request_id: 42,
        allow: true,
        remember: false,
    }));
    assert!(perm_actions.contains(&PopupAction::ResolvePermission {
        request_id: 42,
        allow: false,
        remember: false,
    }));
    assert!(perm_actions.contains(&PopupAction::ResolvePermission {
        request_id: 42,
        allow: false,
        remember: true,
    }));

    let perm_private = PopupKind::PermissionPopover(PermissionPopoverModel {
        request_id: 43,
        origin: "https://meet.example.com".to_string(),
        permission: "microphone".to_string(),
        permission_label: "Mikrofon".to_string(),
        is_private: true,
    });
    let perm_priv_actions = collect_actions_for(&perm_private, &data, 1.0);
    assert!(!perm_priv_actions.contains(&PopupAction::ResolvePermission {
        request_id: 43,
        allow: true,
        remember: true,
    }));
    assert!(!perm_priv_actions.contains(&PopupAction::ResolvePermission {
        request_id: 43,
        allow: false,
        remember: true,
    }));
    assert!(perm_priv_actions.contains(&PopupAction::ResolvePermission {
        request_id: 43,
        allow: true,
        remember: false,
    }));
    assert!(perm_priv_actions.contains(&PopupAction::ResolvePermission {
        request_id: 43,
        allow: false,
        remember: false,
    }));

    // Render all 3 new popovers across ALL 8 D1/D5 themes (including light DawnApricotGlass) & verify opaque + WCAG AA.
    for theme in all_themes() {
        for backdrop in [Color::hex(0x000000), Color::hex(0xFFFFFF)] {
            let base = theme.bg.opaque_over(backdrop);
            let pop_bg = theme.pop_bg.opaque_over(base);
            let input_bg = theme.input_bg.opaque_over(pop_bg);
            assert!(contrast_ratio(theme.fg, pop_bg) >= 4.5);
            assert!(contrast_ratio(theme.fg, input_bg) >= 4.5);
            assert!(contrast_ratio(theme.muted_fg, pop_bg) >= 4.5);
            assert!(contrast_ratio(theme.muted_fg, input_bg) >= 4.5);
        }
        for kind in [&bm_kind, &dl_kind, &perm_normal, &perm_private] {
            let (w, h) = popover_preferred_size(kind, &data, 1.0);
            let buf = render_popover_bgra(kind, &data, theme, 1.0, w as u32, h as u32, None);
            assert_eq!(buf.len(), (w * h * 4) as usize);
            assert!(buf.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
        }
    }

    // Verify TabContextMenu bookmarked label + non-bookmarkable disable + visible focus ring over opaque PillButton.
    let mut bm_ctx = data.clone();
    bm_ctx.target_tab_bookmarked = true;
    bm_ctx.target_tab_bookmarkable = true;
    let (bm_regs, _, _) = build_popover_regions_with_scroll(
        &PopupKind::TabContextMenu(7),
        &bm_ctx,
        252,
        520,
        1.0,
        0,
    );
    assert!(bm_regs.iter().any(|r| matches!(
        &r.kind,
        RegionKind::MenuRow { label, disabled: false, .. } if label == "Yer İminden Kaldır"
    )));

    let mut internal_ctx = data.clone();
    internal_ctx.target_tab_bookmarked = false;
    internal_ctx.target_tab_bookmarkable = false;
    let internal_actions = collect_actions_for(&PopupKind::TabContextMenu(7), &internal_ctx, 1.0);
    assert!(
        !internal_actions.contains(&PopupAction::BookmarkTab(7)),
        "anvil:// tab context menu must disable bookmarking"
    );

    // Keyboard focus ring renders visibly over opaque PrimaryPill / PillButton controls.
    let (pw, ph) = popover_preferred_size(&perm_normal, &data, 1.0);
    let (perm_regs, _, _) =
        build_popover_regions_with_scroll(&perm_normal, &data, pw, ph, 1.0, 0);
    let first_btn_idx = perm_regs
        .iter()
        .position(|r| matches!(r.kind, RegionKind::PillButton { .. }))
        .expect("permission pill button");
    let theme = theme_by_id(ThemeId::SwissInk);
    let unsel = render_popover_bgra_scrolled_sel(
        &perm_normal,
        &data,
        theme,
        1.0,
        pw as u32,
        ph as u32,
        None,
        None,
        0,
    );
    let sel = render_popover_bgra_scrolled_sel(
        &perm_normal,
        &data,
        theme,
        1.0,
        pw as u32,
        ph as u32,
        None,
        Some(first_btn_idx),
        0,
    );
    assert_ne!(
        unsel, sel,
        "selected keyboard focus ring must visibly paint on top of opaque PillButton"
    );
}

#[test]
fn screenshot_preview_popover_hit_tests_anchors_and_renders_all_eight_themes() {
    use crate::theme::contrast_ratio;

    let data = sample_popover_data();
    let path = "C:\\Users\\Test\\Downloads\\AnvilBrowser-Screenshot-20261230-101500.png".to_string();
    let filename = "AnvilBrowser-Screenshot-20261230-101500.png".to_string();

    // Non-16:9 (160x160) premultiplied RGBA thumbnail exercises letterboxing.
    let (tw, th) = (160u32, 160u32);
    let mut pixels = Vec::with_capacity((tw * th * 4) as usize);
    for y in 0..th {
        for x in 0..tw {
            pixels.push(((x * 255) / tw) as u8);
            pixels.push(((y * 255) / th) as u8);
            pixels.push(180);
            pixels.push(255);
        }
    }

    let kind_with_img = PopupKind::ScreenshotPreview(ScreenshotPreviewModel {
        path: path.clone(),
        filename,
        preview_w: tw,
        preview_h: th,
        preview_rgba: pixels.into(),
    });
    let kind_fallback = PopupKind::ScreenshotPreview(ScreenshotPreviewModel {
        path: "C:\\other.png".to_string(),
        filename: "other.png".to_string(),
        preview_w: 0,
        preview_h: 0,
        preview_rgba: std::sync::Arc::from([]),
    });

    // same_slot replaces an open screenshot preview smoothly in place.
    assert!(kind_with_img.same_slot(&kind_fallback));
    assert!(!kind_with_img.same_slot(&PopupKind::MainMenu));

    let (w, h) = popover_preferred_size(&kind_with_img, &data, 1.0);
    assert_eq!((w, h), (312, 286));
    assert_eq!(
        popover_preferred_size(&kind_with_img, &data, 1.5),
        (468, 429)
    );

    // Bottom-right anchor inside windowed viewport (not touching monitor edge) and negative-X monitor.
    let mon = Rect::new(0, 0, 1920, 1080);
    let vp_windowed = Rect::new(100, 80, 1100, 680);
    let anchor = compute_screenshot_preview_anchor(vp_windowed, w, h, 1.0);
    let placed = compute_anchored_popup_rect(anchor, w, h, mon);
    assert_eq!(placed.right(), vp_windowed.right() - 16);
    assert_eq!(placed.bottom(), vp_windowed.bottom() - 16);

    let neg_mon = Rect::new(-1920, 0, 1920, 1080);
    let neg_vp = Rect::new(-1800, 60, 1280, 720);
    let neg_anchor = compute_screenshot_preview_anchor(neg_vp, w, h, 1.0);
    let neg_placed = compute_anchored_popup_rect(neg_anchor, w, h, neg_mon);
    assert_eq!(neg_placed.right(), neg_vp.right() - 16);
    assert_eq!(neg_placed.bottom(), neg_vp.bottom() - 16);
    assert!(neg_placed.x >= neg_mon.x && neg_placed.right() <= neg_mon.right());

    // Zero overlap across all regions.
    let (regions, max_scroll, _) =
        build_popover_regions_with_scroll(&kind_with_img, &data, w, h, 1.0, 0);
    assert_eq!(max_scroll, 0);
    for (i, a) in regions.iter().enumerate() {
        assert!(
            a.rect.x >= 0 && a.rect.y >= 0 && a.rect.right() <= w && a.rect.bottom() <= h,
            "ScreenshotPreview region {i} {:?} overflows {w}x{h}",
            a.rect
        );
        for (j, b) in regions.iter().enumerate().skip(i + 1) {
            let ox = a.rect.x.max(b.rect.x) < a.rect.right().min(b.rect.right());
            let oy = a.rect.y.max(b.rect.y) < a.rect.bottom().min(b.rect.bottom());
            assert!(
                !(ox && oy),
                "ScreenshotPreview regions {i} {:?} and {j} {:?} overlap",
                a.rect,
                b.rect
            );
        }
    }

    // Hit-test thumbnail, Aç, Kopyala, Klasör, and close button explicitly.
    let thumb_r = regions
        .iter()
        .find(|r| matches!(r.kind, RegionKind::ImagePreview))
        .expect("ImagePreview region")
        .rect;
    assert_eq!(
        hit_test_popover_scrolled(
            &kind_with_img,
            &data,
            w,
            h,
            1.0,
            0,
            thumb_r.x + thumb_r.w / 2,
            thumb_r.y + thumb_r.h / 2
        ),
        Some(PopupAction::OpenScreenshot(path.clone()))
    );

    let open_r = regions
        .iter()
        .find(|r| matches!(&r.kind, RegionKind::PrimaryPill { label } if label == "Aç"))
        .expect("Aç PrimaryPill")
        .rect;
    assert_eq!(
        hit_test_popover_scrolled(
            &kind_with_img,
            &data,
            w,
            h,
            1.0,
            0,
            open_r.x + open_r.w / 2,
            open_r.y + open_r.h / 2
        ),
        Some(PopupAction::OpenScreenshot(path.clone()))
    );

    let copy_r = regions
        .iter()
        .find(|r| matches!(&r.kind, RegionKind::PillButton { label, .. } if label == "Kopyala"))
        .expect("Kopyala pill")
        .rect;
    assert_eq!(
        hit_test_popover_scrolled(
            &kind_with_img,
            &data,
            w,
            h,
            1.0,
            0,
            copy_r.x + copy_r.w / 2,
            copy_r.y + copy_r.h / 2
        ),
        Some(PopupAction::CopyScreenshotImage(path.clone()))
    );

    let folder_r = regions
        .iter()
        .find(|r| matches!(&r.kind, RegionKind::PillButton { label, .. } if label == "Klasör"))
        .expect("Klasör pill")
        .rect;
    assert_eq!(
        hit_test_popover_scrolled(
            &kind_with_img,
            &data,
            w,
            h,
            1.0,
            0,
            folder_r.x + folder_r.w / 2,
            folder_r.y + folder_r.h / 2
        ),
        Some(PopupAction::RevealScreenshot(path))
    );

    let close_r = regions
        .iter()
        .find(|r| matches!(r.kind, RegionKind::IconButton { icon: IconId::Close }))
        .expect("Close button")
        .rect;
    assert_eq!(
        hit_test_popover_scrolled(
            &kind_with_img,
            &data,
            w,
            h,
            1.0,
            0,
            close_r.x + close_r.w / 2,
            close_r.y + close_r.h / 2
        ),
        Some(PopupAction::Dismiss)
    );

    // Render across ALL 8 D1 & D5 themes (both image preview and fallback icon box).
    for theme in all_themes() {
        let ratio = contrast_ratio(theme.accent_fg(), theme.accent);
        assert!(
            ratio >= 4.5,
            "{} PrimaryPill accent_fg/accent contrast {:.2} < 4.5",
            theme.name,
            ratio
        );
        let img_buf =
            render_popover_bgra(&kind_with_img, &data, theme, 1.0, w as u32, h as u32, None);
        let fb_buf =
            render_popover_bgra(&kind_fallback, &data, theme, 1.0, w as u32, h as u32, None);
        assert_eq!(img_buf.len(), (w * h * 4) as usize);
        assert_eq!(fb_buf.len(), (w * h * 4) as usize);
        assert_ne!(img_buf, fb_buf);
        assert!(img_buf.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
        assert!(fb_buf.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
        let distinct: HashSet<_> = img_buf
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| (px[0], px[1], px[2]))
            .collect();
        assert!(
            distinct.len() >= 16,
            "{} rendered too few colors ({})",
            theme.name,
            distinct.len()
        );
    }
}

#[test]
fn wave2_site_info_zoom_bookmark_folder_context_ram_and_tab_context_popovers() {
    use crate::theme::contrast_ratio;

    let mut data = sample_popover_data();
    data.current_zoom_percent = 120;
    data.settings
        .site_permissions
        .entry("https://example.com".to_string())
        .or_default()
        .insert("camera".to_string(), true);
    data.settings
        .site_permissions
        .entry("https://example.com".to_string())
        .or_default()
        .insert("notifications".to_string(), false);

    // 1. SiteInfoPopover: HTTPS, permissions cycling, force dark, zoom reset, clear cookies.
    let site_actions = collect_actions_for(&PopupKind::SiteInfoPopover, &data, 1.0);
    assert!(site_actions.contains(&PopupAction::SetSitePermission {
        origin: "https://example.com".to_string(),
        permission: "camera".to_string(),
        state: Some(false), // Allow -> Deny
    }));
    assert!(site_actions.contains(&PopupAction::SetSitePermission {
        origin: "https://example.com".to_string(),
        permission: "microphone".to_string(),
        state: Some(true), // Ask -> Allow
    }));
    assert!(site_actions.contains(&PopupAction::SetSitePermission {
        origin: "https://example.com".to_string(),
        permission: "notifications".to_string(),
        state: None, // Deny -> Ask
    }));
    assert!(site_actions.contains(&PopupAction::ToggleForceDarkDomain(
        "example.com".to_string()
    )));
    assert!(site_actions.contains(&PopupAction::ZoomReset));
    assert!(site_actions.contains(&PopupAction::ClearSiteCookies("example.com".to_string())));

    // Internal page SiteInfoPopover omits web permissions/cookies and shows "Anvil Dahili Sayfa".
    let mut internal_data = data.clone();
    internal_data.current_url = crate::config::HOME_PAGE_URL.to_string();
    internal_data.current_origin.clear();
    internal_data.current_domain.clear();
    internal_data.current_zoom_percent = 100;
    let (int_w, int_h) = popover_preferred_size(&PopupKind::SiteInfoPopover, &internal_data, 1.0);
    let (int_regs, _, _) = build_popover_regions_with_scroll(
        &PopupKind::SiteInfoPopover,
        &internal_data,
        int_w,
        int_h,
        1.0,
        0,
    );
    assert!(int_regs.iter().any(|r| matches!(
        &r.kind,
        RegionKind::StaticLabel { text, .. } if text == "Anvil Dahili Sayfa"
    )));
    assert!(!int_regs
        .iter()
        .any(|r| matches!(r.action, Some(PopupAction::ClearSiteCookies(_)))));

    // 2. ZoomPopover (~224x88 logical px)
    let (zw, zh) = popover_preferred_size(&PopupKind::ZoomPopover, &data, 1.0);
    assert_eq!((zw, zh), (224, 88));
    let zoom_actions = collect_actions_for(&PopupKind::ZoomPopover, &data, 1.0);
    assert!(zoom_actions.contains(&PopupAction::ZoomStep(-10)));
    assert!(zoom_actions.contains(&PopupAction::ZoomStep(10)));
    assert!(zoom_actions.contains(&PopupAction::ZoomReset));
    let mut default_zoom_data = data.clone();
    default_zoom_data.current_zoom_percent = default_zoom_data.settings.default_zoom_percent;
    let def_zoom_actions = collect_actions_for(&PopupKind::ZoomPopover, &default_zoom_data, 1.0);
    assert!(!def_zoom_actions.contains(&PopupAction::ZoomReset));

    // 3. BookmarkFolderPopover (with overflow group tags + open all) & BookmarkContextMenu
    let folder_items = vec![
        Bookmark {
            id: 1,
            url: "https://rust-lang.org/".to_string(),
            title: "Rust".to_string(),
            group_name: "Geliştirme".to_string(),
            created_ms: 1000,
        },
        Bookmark {
            id: 2,
            url: "https://docs.rs/".to_string(),
            title: "Docs.rs".to_string(),
            group_name: "Genel".to_string(),
            created_ms: 2000,
        },
    ];
    let folder_kind = PopupKind::BookmarkFolderPopover {
        title: "Diğer Yer İmleri".to_string(),
        items: folder_items.clone(),
    };
    let (fw, fh) = popover_preferred_size(&folder_kind, &data, 1.0);
    let (f_regs, _, _) =
        build_popover_regions_with_scroll(&folder_kind, &data, fw, fh, 1.0, 0);
    assert!(f_regs.iter().any(|r| matches!(
        &r.kind,
        RegionKind::ListRow { badge: Some(b), .. } if b == "Geliştirme"
    )));
    let folder_actions = collect_actions_for(&folder_kind, &data, 1.0);
    assert!(folder_actions.contains(&PopupAction::Navigate("https://rust-lang.org/".to_string())));
    assert!(folder_actions.contains(&PopupAction::OpenBookmarksInNewTabs(vec![
        "https://rust-lang.org/".to_string(),
        "https://docs.rs/".to_string(),
    ])));

    let bm_ctx_kind = PopupKind::BookmarkContextMenu(folder_items[0].clone());
    let bm_ctx_actions = collect_actions_for(&bm_ctx_kind, &data, 1.0);
    assert!(bm_ctx_actions.contains(&PopupAction::OpenBookmarkInNewTab(
        "https://rust-lang.org/".to_string()
    )));
    assert!(bm_ctx_actions.contains(&PopupAction::OpenBookmarkInSplit(
        "https://rust-lang.org/".to_string()
    )));
    assert!(bm_ctx_actions.contains(&PopupAction::CopyText("https://rust-lang.org/".to_string())));
    assert!(bm_ctx_actions.contains(&PopupAction::EditBookmark(folder_items[0].clone())));
    assert!(bm_ctx_actions.contains(&PopupAction::RemoveBookmarkByUrl(
        "https://rust-lang.org/".to_string()
    )));

    // 4. Editable BookmarkPopover (+ Yeni Klasör & UpdateBookmarkMeta)
    let bm_edit_kind = PopupKind::BookmarkPopover(BookmarkPopoverModel {
        url: "https://example.com/article".to_string(),
        title: "Örnek Başlık".to_string(),
        domain: "example.com".to_string(),
        current_group: "Genel".to_string(),
        groups: vec!["Genel".to_string(), "Okuma".to_string()],
        just_added: false,
        creating_folder: false,
        new_folder_name: String::new(),
    });
    let bm_edit_actions = collect_actions_for(&bm_edit_kind, &data, 1.0);
    assert!(bm_edit_actions.contains(&PopupAction::BookmarkToggleNewFolder(true)));
    assert!(bm_edit_actions.contains(&PopupAction::UpdateBookmarkMeta {
        url: "https://example.com/article".to_string(),
        title: "Örnek Başlık".to_string(),
        group_name: "Genel".to_string(),
    }));
    let (bw, _bh) = popover_preferred_size(&bm_edit_kind, &data, 1.0);
    let edit_r = compute_bookmark_edit_rect(bw, 1.0);
    assert!(!edit_r.is_empty() && edit_r.right() < bw);

    // 5. Rich RamMenu (breakdown subtitle, estimated saved pill, SleepTabNow, AddNeverSleepDomain, SwitchToTab)
    let (rw, rh) = popover_preferred_size(&PopupKind::RamMenu, &data, 1.0);
    let (ram_regs, _, _) =
        build_popover_regions_with_scroll(&PopupKind::RamMenu, &data, rw, rh, 1.0, 0);
    assert!(ram_regs.iter().any(|r| matches!(
        &r.kind,
        RegionKind::StaticLabel { text, .. } if text == "Ana: 34 MB · WebView2: 118 MB · 6 süreç"
    )));
    assert!(ram_regs.iter().any(|r| matches!(
        &r.kind,
        RegionKind::Chip { label, .. } if label == "~325 MB tasarruf"
    )));
    let ram_actions = collect_actions_for(&PopupKind::RamMenu, &data, 1.0);
    assert!(ram_actions.contains(&PopupAction::SleepAllInactive));
    assert!(ram_actions.contains(&PopupAction::SleepTabNow(10)));
    assert!(ram_actions.contains(&PopupAction::AddNeverSleepDomain(
        "doc.rust-lang.org".to_string()
    )));
    assert!(ram_actions.contains(&PopupAction::SwitchToTab(11)));

    // 6. TabContextMenu polish: Alt+P gated on target_is_focused + vertical label "Alttakileri Kapat"
    let mut left_unfocused = data.clone();
    left_unfocused.target_is_focused = false;
    left_unfocused.settings.tab_bar_position = TabBarPosition::Left;
    let (cw, ch) = popover_preferred_size(&PopupKind::TabContextMenu(7), &left_unfocused, 1.0);
    let (left_regs, _, _) = build_popover_regions_with_scroll(
        &PopupKind::TabContextMenu(7),
        &left_unfocused,
        cw,
        ch,
        1.0,
        0,
    );
    assert!(left_regs.iter().any(|r| matches!(
        &r.kind,
        RegionKind::MenuRow { label, shortcut, .. } if label == "Sabitle" && shortcut.is_empty()
    )));
    assert!(left_regs.iter().any(|r| matches!(
        &r.kind,
        RegionKind::MenuRow { label, .. } if label == "Alttakileri Kapat"
    )));

    let mut top_focused = data.clone();
    top_focused.target_is_focused = true;
    top_focused.settings.tab_bar_position = TabBarPosition::Top;
    let (top_regs, _, _) = build_popover_regions_with_scroll(
        &PopupKind::TabContextMenu(7),
        &top_focused,
        cw,
        ch,
        1.0,
        0,
    );
    assert!(top_regs.iter().any(|r| matches!(
        &r.kind,
        RegionKind::MenuRow { label, shortcut, .. } if label == "Sabitle" && shortcut == "Alt+P"
    )));
    assert!(top_regs.iter().any(|r| matches!(
        &r.kind,
        RegionKind::MenuRow { label, .. } if label == "Sağdakileri Kapat"
    )));

    // 7. Render all new popovers across ALL 8 themes (including D1c) with opaque BGRA & WCAG AA.
    for kind in [
        PopupKind::SiteInfoPopover,
        PopupKind::ZoomPopover,
        folder_kind,
        bm_ctx_kind,
        bm_edit_kind,
        PopupKind::RamMenu,
    ] {
        let (pw, ph) = popover_preferred_size(&kind, &data, 1.0);
        for theme in all_themes() {
            assert!(contrast_ratio(theme.fg, theme.pop_bg.opaque_over(theme.bg.opaque_over(if theme.is_dark { Color::hex(0x000000) } else { Color::hex(0xFFFFFF) }))) >= 4.5);
            let buf = render_popover_bgra(&kind, &data, theme, 1.0, pw as u32, ph as u32, None);
            assert_eq!(buf.len(), (pw * ph * 4) as usize);
            assert!(buf.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
        }
    }
}

#[test]
fn wave3_nav_history_and_workspace_context_menu_layouts_and_rendering() {
    let mut data = sample_popover_data();
    data.workspaces = vec![
        (1, "Genel".to_string(), "GN".to_string()),
        (2, "Oyun".to_string(), "OY".to_string()),
    ];

    // 1. NavHistoryMenu (Back & Forward) hit-tests JumpTabHistory entries and renders cleanly.
    let nav_back = PopupKind::NavHistoryMenu {
        forward: false,
        entries: vec![
            (2, "https://docs.rs/".to_string()),
            (1, "https://example.com/".to_string()),
            (0, "anvil://home".to_string()),
        ],
    };
    let (nw, nh) = popover_preferred_size(&nav_back, &data, 1.0);
    assert!(nw > 200 && nh > 100);
    let back_actions = collect_actions_for(&nav_back, &data, 1.0);
    assert!(back_actions.contains(&PopupAction::JumpTabHistory(2)));
    assert!(back_actions.contains(&PopupAction::JumpTabHistory(1)));
    assert!(back_actions.contains(&PopupAction::JumpTabHistory(0)));

    let nav_fwd = PopupKind::NavHistoryMenu {
        forward: true,
        entries: vec![(4, "https://rust-lang.org/".to_string())],
    };
    let fwd_actions = collect_actions_for(&nav_fwd, &data, 1.0);
    assert!(fwd_actions.contains(&PopupAction::JumpTabHistory(4)));

    // 2. WorkspaceContextMenu (menu mode): all 4 actions present when >1 workspace.
    let ws_menu = PopupKind::WorkspaceContextMenu {
        workspace_id: 2,
        renaming: false,
        name_draft: "Oyun".to_string(),
    };
    let ws_actions = collect_actions_for(&ws_menu, &data, 1.0);
    assert!(ws_actions.contains(&PopupAction::SleepWorkspaceInactiveTabs(2)));
    assert!(ws_actions.contains(&PopupAction::CreateWorkspaceQuick));
    assert!(ws_actions.contains(&PopupAction::BeginRenameWorkspace(2)));
    assert!(ws_actions.contains(&PopupAction::DeleteWorkspaceFromMenu(2)));

    // When only 1 workspace exists, DeleteWorkspaceFromMenu must be disabled.
    let mut single_ws_data = data.clone();
    single_ws_data.workspaces = vec![(1, "Genel".to_string(), "GN".to_string())];
    let single_ws_actions = collect_actions_for(
        &PopupKind::WorkspaceContextMenu {
            workspace_id: 1,
            renaming: false,
            name_draft: "Genel".to_string(),
        },
        &single_ws_data,
        1.0,
    );
    assert!(!single_ws_actions.contains(&PopupAction::DeleteWorkspaceFromMenu(1)));

    // 3. WorkspaceContextMenu (inline rename mode): edit rect fits cleanly and Save gates on non-empty.
    let ws_rename = PopupKind::WorkspaceContextMenu {
        workspace_id: 2,
        renaming: true,
        name_draft: "Tasarım".to_string(),
    };
    let (rw, rh) = popover_preferred_size(&ws_rename, &data, 1.0);
    let er = compute_workspace_rename_edit_rect(rw, 1.0);
    assert!(er.x > 0 && er.y > 0 && er.right() < rw && er.bottom() < rh);
    let rename_actions = collect_actions_for(&ws_rename, &data, 1.0);
    assert!(rename_actions.contains(&PopupAction::Dismiss));
    assert!(rename_actions.contains(&PopupAction::RenameWorkspace(2, "Tasarım".to_string())));

    let ws_rename_empty = PopupKind::WorkspaceContextMenu {
        workspace_id: 2,
        renaming: true,
        name_draft: "   ".to_string(),
    };
    let empty_actions = collect_actions_for(&ws_rename_empty, &data, 1.0);
    assert!(!empty_actions
        .iter()
        .any(|a| matches!(a, PopupAction::RenameWorkspace(..))));

    // 4. Render all Wave 3 popovers across all 8 themes with fully opaque BGRA pixels.
    for kind in [nav_back, nav_fwd, ws_menu, ws_rename] {
        let (pw, ph) = popover_preferred_size(&kind, &data, 1.0);
        for theme in all_themes() {
            let buf = render_popover_bgra(&kind, &data, theme, 1.0, pw as u32, ph as u32, None);
            assert_eq!(buf.len(), (pw * ph * 4) as usize);
            assert!(buf.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
        }
    }
}

#[cfg(windows)]
#[test]
fn popover_edit_input_syncs_st_kind_for_bookmark_and_workspace_actions() {
    use super::host_procs::sync_popover_edit_input;

    let data = sample_popover_data();

    // 1. BookmarkPopover title edit updates st.kind so clicking Kaydet emits the updated title.
    let mut bm_kind = PopupKind::BookmarkPopover(BookmarkPopoverModel {
        url: "https://example.com/docs".to_string(),
        title: "Original Title".to_string(),
        domain: "example.com".to_string(),
        current_group: "Genel".to_string(),
        groups: vec!["Genel".to_string(), "İş".to_string()],
        just_added: false,
        creating_folder: false,
        new_folder_name: String::new(),
    });
    assert_eq!(
        sync_popover_edit_input(&mut bm_kind, "Edited Bookmark".to_string()),
        Some(PopupAction::BookmarkEditInput("Edited Bookmark".to_string()))
    );
    let actions = collect_actions_for(&bm_kind, &data, 1.0);
    assert!(actions.contains(&PopupAction::UpdateBookmarkMeta {
        url: "https://example.com/docs".to_string(),
        title: "Edited Bookmark".to_string(),
        group_name: "Genel".to_string(),
    }));

    // 2. BookmarkPopover new-folder mode updates new_folder_name so Klasör Ekle emits it.
    if let PopupKind::BookmarkPopover(ref mut m) = bm_kind {
        m.creating_folder = true;
    }
    assert_eq!(
        sync_popover_edit_input(&mut bm_kind, "Araştırma".to_string()),
        Some(PopupAction::BookmarkEditInput("Araştırma".to_string()))
    );
    let folder_actions = collect_actions_for(&bm_kind, &data, 1.0);
    assert!(folder_actions.contains(&PopupAction::BookmarkCreateFolder("Araştırma".to_string())));

    // 3. WorkspaceContextMenu rename mode updates name_draft so Kaydet emits the new name.
    let mut ws_kind = PopupKind::WorkspaceContextMenu {
        workspace_id: 2,
        renaming: true,
        name_draft: "Oyun".to_string(),
    };
    assert_eq!(
        sync_popover_edit_input(&mut ws_kind, "Geliştirme".to_string()),
        Some(PopupAction::WorkspaceRenameInput("Geliştirme".to_string()))
    );
    let ws_actions = collect_actions_for(&ws_kind, &data, 1.0);
    assert!(ws_actions.contains(&PopupAction::RenameWorkspace(2, "Geliştirme".to_string())));
}

#[test]
fn wave2_missing_sha256_save_password_url_context_and_shortcuts_menu_actions() {
    // 1. Flaw #12 UI: Missing SHA-256 displays "Sürüm Sayfasını Aç" -> PopupAction::OpenReleasePage.
    let mut data = sample_popover_data();
    data.update_available_version = Some("0.10.0".to_string());
    data.update_missing_sha256 = true;
    let upd_actions = collect_actions_for(
        &PopupKind::SettingsDrawer(SettingsCategory::Updates),
        &data,
        1.0,
    );
    assert!(upd_actions.contains(&PopupAction::OpenReleasePage));
    assert!(!upd_actions.contains(&PopupAction::InstallUpdate));

    // 2. UX #2: SavePasswordPopover emits ConfirmSaveCapturedPassword, NeverSavePasswordForDomain, Dismiss.
    let save_kind = PopupKind::SavePasswordPopover(SavePasswordModel {
        host: "example.com".to_string(),
        username: "alice@example.com".to_string(),
        password_mask: "••••••••".to_string(),
        is_update: false,
    });
    let save_actions = collect_actions_for(&save_kind, &data, 1.0);
    assert!(save_actions.contains(&PopupAction::ConfirmSaveCapturedPassword));
    assert!(save_actions.contains(&PopupAction::NeverSavePasswordForDomain(
        "example.com".to_string()
    )));
    assert!(save_actions.contains(&PopupAction::Dismiss));
    let (sw, sh) = popover_preferred_size(&save_kind, &data, 1.0);
    let save_buf = render_popover_bgra(&save_kind, &data, theme_by_id(ThemeId::SunsetGlass), 1.0, sw as u32, sh as u32, None);
    assert_eq!(save_buf.len(), (sw * sh * 4) as usize);

    // 3. UX #4: UrlBarContextMenu and TabContextMenu CopyCleanTabUrl.
    let url_ctx = PopupKind::UrlBarContextMenu(UrlBarContextModel {
        has_selection: true,
        has_text: true,
        can_paste: true,
        can_copy_clean: true,
    });
    let url_actions = collect_actions_for(&url_ctx, &data, 1.0);
    assert!(url_actions.contains(&PopupAction::UrlBarCut));
    assert!(url_actions.contains(&PopupAction::UrlBarCopy));
    assert!(url_actions.contains(&PopupAction::UrlBarCopyClean));
    assert!(url_actions.contains(&PopupAction::UrlBarPaste));
    assert!(url_actions.contains(&PopupAction::UrlBarPasteAndGo));
    assert!(url_actions.contains(&PopupAction::UrlBarSelectAll));

    let tab_actions = collect_actions_for(&PopupKind::TabContextMenu(7), &data, 1.0);
    assert!(tab_actions.contains(&PopupAction::CopyCleanTabUrl(7)));

    // 4. UX #10: MainMenu includes OpenShortcuts.
    let main_actions = collect_actions_for(&PopupKind::MainMenu, &data, 1.0);
    assert!(main_actions.contains(&PopupAction::OpenShortcuts));
}

#[test]
fn wave3_tab_switcher_tab_search_media_hub_tab_group_and_omnibox_popovers() {
    use super::host_procs::sync_popover_edit_input;

    let mut data = sample_popover_data();
    data.active_workspace_groups = vec![
        (
            42,
            "PR #42".to_string(),
            crate::session::TabGroupColor::Emerald,
        ),
        (
            43,
            "Araştırma".to_string(),
            crate::session::TabGroupColor::Violet,
        ),
    ];
    data.target_tab_group_id = Some(42);

    // 1. UX #3a: Visual MRU TabSwitcher with 14 tabs keeps selected card visible & renders across all 8 themes.
    let switcher_items: Vec<TabSwitcherEntry> = (1..=14u64)
        .map(|i| TabSwitcherEntry {
            tab_id: i,
            title: format!("Sekme {i}"),
            domain: format!("site{i}.example.com"),
            is_sleeping: i % 4 == 0,
            playing_audio: i == 2,
            muted: i == 3,
            preview_path: None,
        })
        .collect();
    let switcher_kind = PopupKind::TabSwitcher {
        items: switcher_items,
        selected: 11,
    };
    let switcher_actions = collect_actions_for(&switcher_kind, &data, 1.0);
    assert!(
        switcher_actions.contains(&PopupAction::SwitchToTab(12)),
        "sliding window must include selected tab_id=12"
    );
    let (sw, sh) = popover_preferred_size(&switcher_kind, &data, 1.0);
    for theme in all_themes() {
        let buf = render_popover_bgra(&switcher_kind, &data, theme, 1.0, sw as u32, sh as u32, None);
        assert_eq!(buf.len(), (sw * sh * 4) as usize);
    }

    // 2. UX #3b: Cross-Workspace TabSearch has NO 8-item cap, supports scroll, inline close & closed tabs.
    data.tab_search_open = (1..=15u64)
        .map(|i| TabSearchOpenEntry {
            tab_id: i,
            workspace_id: if i <= 8 { 1 } else { 2 },
            workspace_name: if i <= 8 { "Genel".to_string() } else { "İş".to_string() },
            title: format!("Açık Sekme {i}"),
            domain: format!("app{i}.example.com"),
            url: format!("https://app{i}.example.com"),
            is_active: i == 1,
            is_sleeping: i == 5,
            playing_audio: i == 9,
            muted: false,
        })
        .collect();
    data.tab_search_closed = vec![
        TabSearchClosedEntry {
            closed_index: 0,
            title: "Kapatılan Sayfa A".to_string(),
            domain: "a.example.com".to_string(),
            url: "https://a.example.com".to_string(),
        },
        TabSearchClosedEntry {
            closed_index: 1,
            title: "Kapatılan Sayfa B".to_string(),
            domain: "b.example.com".to_string(),
            url: "https://b.example.com".to_string(),
        },
    ];
    let mut search_kind = PopupKind::TabSearch {
        query: String::new(),
    };
    let (tsw, tsh) = popover_preferred_size(&search_kind, &data, 1.0);
    let (ts_regions, ts_max_scroll, _) =
        build_popover_regions_with_scroll(&search_kind, &data, tsw, tsh, 1.0, 0);
    assert!(ts_max_scroll > 0, "15 open + 2 closed tabs should scroll");
    let ts_actions: Vec<PopupAction> = ts_regions.into_iter().filter_map(|r| r.action).collect();
    for id in 1..=15u64 {
        let ws_id = if id <= 8 { 1 } else { 2 };
        assert!(ts_actions.contains(&PopupAction::FocusMediaTab(ws_id, id)));
        assert!(ts_actions.contains(&PopupAction::CloseTabFromSearch(id)));
    }
    assert!(ts_actions.contains(&PopupAction::ReopenClosedTabAt(0)));
    assert!(ts_actions.contains(&PopupAction::ReopenClosedTabAt(1)));
    assert_eq!(
        sync_popover_edit_input(&mut search_kind, "İş".to_string()),
        Some(PopupAction::TabSearchQuery("İş".to_string()))
    );
    assert_eq!(
        search_kind,
        PopupKind::TabSearch {
            query: "İş".to_string()
        }
    );

    // 3. UX #6: Global MediaHubPopover emits Focus, Mute, Play/Pause, PiP across all 8 themes.
    data.media_hub_items = vec![
        MediaHubEntry {
            tab_id: 21,
            workspace_id: 1,
            workspace_name: "Genel".to_string(),
            title: "Lo-fi Stream".to_string(),
            domain: "youtube.com".to_string(),
            playing_audio: true,
            muted: false,
        },
        MediaHubEntry {
            tab_id: 22,
            workspace_id: 2,
            workspace_name: "İş".to_string(),
            title: "Team Standup".to_string(),
            domain: "meet.google.com".to_string(),
            playing_audio: false,
            muted: true,
        },
    ];
    let media_actions = collect_actions_for(&PopupKind::MediaHubPopover, &data, 1.0);
    assert!(media_actions.contains(&PopupAction::FocusMediaTab(1, 21)));
    assert!(media_actions.contains(&PopupAction::ToggleMuteTab(21)));
    assert!(media_actions.contains(&PopupAction::ToggleMediaPlayback(21)));
    assert!(media_actions.contains(&PopupAction::RequestMediaPip(21)));
    assert!(media_actions.contains(&PopupAction::FocusMediaTab(2, 22)));
    let (mw, mh) = popover_preferred_size(&PopupKind::MediaHubPopover, &data, 1.0);
    for theme in all_themes() {
        let buf = render_popover_bgra(
            &PopupKind::MediaHubPopover,
            &data,
            theme,
            1.0,
            mw as u32,
            mh as u32,
            None,
        );
        assert_eq!(buf.len(), (mw * mh * 4) as usize);
    }

    // 4. UX #9: TabGroupContextMenu (normal + rename EDIT) and TabContextMenu group + duplicates.
    let group_ctx = PopupKind::TabGroupContextMenu {
        group_id: 42,
        renaming: false,
        name_draft: "PR #42".to_string(),
    };
    let group_actions = collect_actions_for(&group_ctx, &data, 1.0);
    for &color in crate::session::TabGroupColor::all() {
        assert!(group_actions.contains(&PopupAction::SetTabGroupColor(42, color)));
    }
    assert!(group_actions.contains(&PopupAction::BeginRenameTabGroup(42)));
    assert!(group_actions.contains(&PopupAction::CycleTabGroupColor(42)));
    assert!(group_actions.contains(&PopupAction::SleepTabGroup(42)));
    assert!(group_actions.contains(&PopupAction::UngroupTabGroup(42)));
    assert!(group_actions.contains(&PopupAction::CloseTabGroup(42)));

    let mut group_rename = PopupKind::TabGroupContextMenu {
        group_id: 42,
        renaming: true,
        name_draft: "PR #42".to_string(),
    };
    assert_eq!(
        sync_popover_edit_input(&mut group_rename, "Release v0.10".to_string()),
        Some(PopupAction::TabGroupRenameInput("Release v0.10".to_string()))
    );
    let rename_actions = collect_actions_for(&group_rename, &data, 1.0);
    assert!(rename_actions.contains(&PopupAction::RenameTabGroup(
        42,
        "Release v0.10".to_string()
    )));

    let tab_actions = collect_actions_for(&PopupKind::TabContextMenu(7), &data, 1.0);
    assert!(tab_actions.contains(&PopupAction::AddTabToNewGroup(7)));
    assert!(tab_actions.contains(&PopupAction::SetTabGroup(7, None)));
    assert!(tab_actions.contains(&PopupAction::SetTabGroup(7, Some(43))));
    assert!(tab_actions.contains(&PopupAction::CloseDuplicateTabs));

    let main_actions = collect_actions_for(&PopupKind::MainMenu, &data, 1.0);
    assert!(main_actions.contains(&PopupAction::OpenTabSearch));

    // 5. UX #8: Autocomplete custom actions for Calculator, Bang shortcut, and Search suggestion.
    data.autocomplete_items = vec![
        AutocompleteEntry {
            kind_label: "Hesapla".to_string(),
            title: "= 42".to_string(),
            url: "6 * 7".to_string(),
            tab_id: None,
            custom_action: Some(PopupAction::CopyText("42".to_string())),
        },
        AutocompleteEntry {
            kind_label: "Kısayol".to_string(),
            title: "!gh — GitHub".to_string(),
            url: "GitHub araması".to_string(),
            tab_id: None,
            custom_action: Some(PopupAction::FillUrlEdit("!gh ".to_string())),
        },
        AutocompleteEntry {
            kind_label: "Öneri".to_string(),
            title: "rust programming language".to_string(),
            url: "https://duckduckgo.com/?q=rust+programming+language".to_string(),
            tab_id: None,
            custom_action: None,
        },
    ];
    let ac_actions = collect_actions_for(&PopupKind::Autocomplete, &data, 1.0);
    assert!(ac_actions.contains(&PopupAction::CopyText("42".to_string())));
    assert!(ac_actions.contains(&PopupAction::FillUrlEdit("!gh ".to_string())));
    assert!(ac_actions.contains(&PopupAction::Navigate(
        "https://duckduckgo.com/?q=rust+programming+language".to_string()
    )));
}

#[test]
fn wave3b_tab_context_menu_move_to_new_window_enabled_and_disabled_states() {
    use crate::session::BrowserSession;

    // 1. Enabled when can_detach_to_window == true (total_tab_count > 1 && !active_download).
    let mut data = sample_popover_data();
    data.can_detach_to_window = true;
    let (w, h) = popover_preferred_size(&PopupKind::TabContextMenu(7), &data, 1.0);
    let (regs_enabled, _, _) =
        build_popover_regions_with_scroll(&PopupKind::TabContextMenu(7), &data, w, h, 1.0, 0);
    assert!(regs_enabled.iter().any(|r| {
        r.action == Some(PopupAction::MoveTabToNewWindow(7))
            && matches!(
                &r.kind,
                RegionKind::MenuRow { label, disabled, .. }
                    if label == "Yeni Pencereye Taşı" && !disabled
            )
    }));

    // 2. Disabled when can_detach_to_window == false (e.g. total_tab_count == 1 or active_download == true).
    let mut disabled_data = data.clone();
    disabled_data.can_detach_to_window = false;
    let (regs_disabled, _, _) = build_popover_regions_with_scroll(
        &PopupKind::TabContextMenu(7),
        &disabled_data,
        w,
        h,
        1.0,
        0,
    );
    assert!(regs_disabled.iter().any(|r| {
        r.action.is_none()
            && matches!(
                &r.kind,
                RegionKind::MenuRow { label, disabled, .. }
                    if label == "Yeni Pencereye Taşı" && *disabled
            )
    }));

    // 3. Verify the exact eligibility rule against BrowserSession using meaningful_open_tab_count:
    //    default 3-workspace session with 1 tab in Genel has total_tab_count()==3 but
    //    meaningful_open_tab_count()==1, so single-tab detach MUST be blocked while merge IS allowed!
    let mut session = BrowserSession::new_default(1000);
    assert_eq!(session.total_tab_count(), 3);
    assert_eq!(session.meaningful_open_tab_count(), 1);
    let t1 = session.focused_tab_id();
    let can_detach = |s: &BrowserSession, tid| {
        s.meaningful_open_tab_count() > 1 && s.tab(tid).is_some_and(|t| !t.active_download)
    };
    let can_merge = |s: &BrowserSession, tid, has_other_window: bool| {
        has_other_window && s.tab(tid).is_some_and(|t| !t.active_download)
    };
    assert!(
        !can_detach(&session, t1),
        "single-tab window with 3 default workspaces must NOT be detachable"
    );
    assert!(
        can_merge(&session, t1, true),
        "single-tab window MUST still be mergeable into another open window"
    );

    let t2 = session.open_tab("https://example.com".to_string(), 1002);
    assert_eq!(session.meaningful_open_tab_count(), 2);
    assert!(can_detach(&session, t2), "multi-tab without download must be detachable");

    session.tab_mut(t2).unwrap().active_download = true;
    assert!(
        !can_detach(&session, t2),
        "tab with active_download must not be detachable"
    );
    assert!(
        !can_merge(&session, t2, true),
        "tab with active_download must not be mergeable"
    );

    // 4. Verify "Diğer Pencereye Birleştir" menu row visibility & action in TabContextMenu.
    let mut merge_data = sample_popover_data();
    merge_data.can_detach_to_window = false;
    merge_data.can_merge_to_other_window = true;
    let (mw, mh) = popover_preferred_size(&PopupKind::TabContextMenu(7), &merge_data, 1.0);
    let (regs_merge, _, _) =
        build_popover_regions_with_scroll(&PopupKind::TabContextMenu(7), &merge_data, mw, mh, 1.0, 0);
    assert!(regs_merge.iter().any(|r| {
        r.action == Some(PopupAction::MergeTabToOtherWindow(7))
            && matches!(
                &r.kind,
                RegionKind::MenuRow { label, disabled, .. }
                    if label == "Diğer Pencereye Birleştir" && !disabled
            )
    }));
    // When no other window exists (can_merge_to_other_window == false), row is hidden.
    assert!(!regs_enabled.iter().any(|r| {
        r.action == Some(PopupAction::MergeTabToOtherWindow(7))
    }));
}

#[test]
fn tab_context_menu_scrolls_kapat_into_view_at_clamped_768p_hidpi() {
    let mut data = sample_popover_data();
    data.active_workspace_groups = vec![
        (10, "İş".to_string(), crate::session::TabGroupColor::Blue),
        (11, "Araştırma".to_string(), crate::session::TabGroupColor::Emerald),
    ];
    data.target_tab_group_id = Some(10);

    let dpi = 1.5;
    let (pref_w, pref_h) = popover_preferred_size(&PopupKind::TabContextMenu(7), &data, dpi);
    // Simulate a 768p monitor at 150% DPI clamping the popover height well below preferred height.
    let clamped_h = (pref_h / 2).max(320);
    assert!(
        clamped_h < pref_h,
        "clamped height {clamped_h} must be smaller than preferred height {pref_h}"
    );
    let (_, max_scroll, content_clip) = build_popover_regions_with_scroll(
        &PopupKind::TabContextMenu(7),
        &data,
        pref_w,
        clamped_h,
        dpi,
        0,
    );
    assert!(
        content_clip.is_some(),
        "TabContextMenu must expose a scrollable content_clip"
    );
    assert!(
        max_scroll > 0,
        "clamped TabContextMenu at 150% DPI must be scrollable (max_scroll={max_scroll})"
    );

    // At scroll == max_scroll, the bottom "Kapat" action must be visible and hit-testable.
    let (scrolled_regs, _, clip) = build_popover_regions_with_scroll(
        &PopupKind::TabContextMenu(7),
        &data,
        pref_w,
        clamped_h,
        dpi,
        max_scroll,
    );
    let clip_rect = clip.expect("content_clip");
    let close_reg = scrolled_regs
        .iter()
        .find(|r| r.action == Some(PopupAction::CloseTab(7)))
        .expect("CloseTab region present");
    assert!(
        close_reg.rect.y >= clip_rect.y && close_reg.rect.bottom() <= clip_rect.bottom(),
        "Kapat {:?} must fit inside clip {:?} when scrolled to max_scroll={max_scroll}",
        close_reg.rect,
        clip_rect
    );
    let cx = close_reg.rect.x + close_reg.rect.w / 2;
    let cy = close_reg.rect.y + close_reg.rect.h / 2;
    assert_eq!(
        hit_test_popover_scrolled(
            &PopupKind::TabContextMenu(7),
            &data,
            pref_w,
            clamped_h,
            dpi,
            max_scroll,
            cx,
            cy,
        ),
        Some(PopupAction::CloseTab(7))
    );
}

#[cfg(windows)]
#[test]
fn tab_search_keyboard_selection_excludes_inline_close_button() {
    let mut data = sample_popover_data();
    data.tab_search_open = vec![
        TabSearchOpenEntry {
            tab_id: 1,
            workspace_id: 1,
            workspace_name: "Genel".to_string(),
            title: "First Tab".to_string(),
            domain: "first.example".to_string(),
            url: "https://first.example/".to_string(),
            is_active: true,
            is_sleeping: false,
            playing_audio: false,
            muted: false,
        },
        TabSearchOpenEntry {
            tab_id: 2,
            workspace_id: 1,
            workspace_name: "Genel".to_string(),
            title: "Second Tab".to_string(),
            domain: "second.example".to_string(),
            url: "https://second.example/".to_string(),
            is_active: false,
            is_sleeping: false,
            playing_audio: false,
            muted: false,
        },
    ];
    data.tab_search_closed = vec![TabSearchClosedEntry {
        closed_index: 0,
        title: "Closed Tab".to_string(),
        domain: "closed.example".to_string(),
        url: "https://closed.example/".to_string(),
    }];

    let kind = PopupKind::TabSearch {
        query: String::new(),
    };
    let (w, h) = popover_preferred_size(&kind, &data, 1.0);
    let (regions, _, _) = build_popover_regions_with_scroll(&kind, &data, w, h, 1.0, 0);

    // Inline close buttons MUST still exist for mouse clicks.
    assert!(regions
        .iter()
        .any(|r| r.action == Some(PopupAction::CloseTabFromSearch(1))));
    assert!(regions
        .iter()
        .any(|r| r.action == Some(PopupAction::CloseTabFromSearch(2))));

    // Keyboard interactive cycle MUST exclude CloseTabFromSearch so Down + Enter switches to Tab 2.
    let kb_indices = super::host_procs::interactive_region_indices(&kind, &regions);
    let kb_actions: Vec<Option<PopupAction>> = kb_indices
        .iter()
        .map(|&i| regions[i].action.clone())
        .collect();
    assert!(
        !kb_actions
            .iter()
            .any(|a| matches!(a, Some(PopupAction::CloseTabFromSearch(_)))),
        "keyboard cycling must never land on CloseTabFromSearch: {kb_actions:?}"
    );
    assert_eq!(kb_actions[0], Some(PopupAction::FocusMediaTab(1, 1)));
    assert_eq!(kb_actions[1], Some(PopupAction::FocusMediaTab(1, 2)));
    assert_eq!(kb_actions[2], Some(PopupAction::ReopenClosedTabAt(0)));
}

#[test]
fn library_drawer_scrolls_up_to_50_items_across_history_bookmarks_and_downloads() {
    let mut data = sample_popover_data();
    data.history = (1..=60i64)
        .map(|i| HistoryEntry {
            id: i,
            url: format!("https://video.example.com/watch?v={i}"),
            title: format!("Video #{i}"),
            visit_count: if i % 2 == 0 { 2 } else { 1 },
            last_visited_ms: 100_000 - i,
        })
        .collect();
    data.bookmarks = (1..=35i64)
        .map(|i| Bookmark {
            id: i,
            url: format!("https://bm{i}.example.com/"),
            title: format!("Bookmark #{i}"),
            group_name: "Genel".to_string(),
            created_ms: 100_000 - i,
        })
        .collect();
    data.downloads = (1..=30i64)
        .map(|i| DownloadEntry {
            id: i,
            url: format!("https://dl.example.com/file-{i}.zip"),
            filename: format!("file-{i}.zip"),
            dest_path: format!(r"C:\Downloads\file-{i}.zip"),
            status: "completed".to_string(),
            created_ms: 100_000 - i,
            bytes_received: 1024,
            total_bytes: Some(1024),
        })
        .collect();

    // 1. History tab: caps at 50 (not 8!), exposes content_clip & max_scroll > 0, and item #50 is reachable at max_scroll.
    let hist_kind = PopupKind::LibraryDrawer(LibraryTab::History);
    let (w, h) = popover_preferred_size(&hist_kind, &data, 1.0);
    let (regs0, max_scroll, clip_opt) =
        build_popover_regions_with_scroll(&hist_kind, &data, w, h, 1.0, 0);
    let clip = clip_opt.expect("LibraryDrawer(History) must have scrollable content_clip");
    assert!(max_scroll > 0, "50 history items must scroll");
    let nav_count = regs0
        .iter()
        .filter(|r| {
            matches!(
                &r.action,
                Some(PopupAction::Navigate(u)) if u.starts_with("https://video.example.com/")
            )
        })
        .count();
    assert_eq!(nav_count, 50, "LibraryDrawer must expose up to 50 items");

    let (regs_end, _, _) =
        build_popover_regions_with_scroll(&hist_kind, &data, w, h, 1.0, max_scroll);
    let item50 = regs_end
        .iter()
        .find(|r| {
            r.action
                == Some(PopupAction::Navigate(
                    "https://video.example.com/watch?v=50".to_string(),
                ))
        })
        .expect("50th history item must exist");
    assert!(
        item50.rect.y >= clip.y && item50.rect.bottom() <= clip.bottom(),
        "50th item {:?} must scroll into clip {:?}",
        item50.rect,
        clip
    );
    let hit50 = hit_test_popover_scrolled(
        &hist_kind,
        &data,
        w,
        h,
        1.0,
        max_scroll,
        item50.rect.x + item50.rect.w / 2,
        item50.rect.y + item50.rect.h / 2,
    );
    assert_eq!(
        hit50,
        Some(PopupAction::Navigate(
            "https://video.example.com/watch?v=50".to_string()
        ))
    );

    // 2. Bookmarks & Downloads tabs also scroll cleanly and render without panics.
    for tab in [LibraryTab::Bookmarks, LibraryTab::Downloads] {
        let kind = PopupKind::LibraryDrawer(tab);
        let (_, ms, c) = build_popover_regions_with_scroll(&kind, &data, w, h, 1.0, 0);
        assert!(c.is_some(), "LibraryDrawer({tab:?}) must expose content_clip");
        assert!(ms > 0, "LibraryDrawer({tab:?}) must be scrollable");
        let buf = render_popover_bgra_scrolled(
            &kind,
            &data,
            theme_by_id(ThemeId::default()),
            1.0,
            w as u32,
            h as u32,
            None,
            ms,
        );
        assert_eq!(buf.len(), (w * h * 4) as usize);
    }
}
