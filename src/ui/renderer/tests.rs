use std::collections::HashSet;

use super::*;
use crate::config::HOME_PAGE_URL;
use crate::theme::{all_themes, theme_by_id, ThemeId};
use crate::ui::layout::compute_layout;

#[test]
fn chrome_renderer_produces_bgra_frame_for_all_eight_themes() {
    let mut renderer = ChromeRenderer::new();
    let tab_ids = [1u64, 2, 3];
    let ws_ids = [1u64, 2, 3];
    let layout = compute_layout(1280, 720, 1.0, true, false, Some(0.5), &tab_ids, 0, &ws_ids);

    for theme in all_themes() {
        let state = ChromeRenderState::sample(theme, &layout);
        let buf = renderer.render_to_bgra(1280, 720, &state);
        assert_eq!(
            buf.len(),
            1280 * 720 * 4,
            "wrong BGRA buffer size for {}",
            theme.name
        );

        let mut unique_colors = HashSet::new();
        for px in buf.as_chunks::<4>().0 {
            assert_eq!(
                px[3], 255,
                "pixel must be opaque after base theme.bg fill for {}",
                theme.name
            );
            unique_colors.insert((px[0], px[1], px[2]));
        }
        assert!(
            unique_colors.len() >= 12,
            "{} rendered too few distinct colors ({}) — likely blank fill",
            theme.name,
            unique_colors.len()
        );
    }
}

#[test]
fn chrome_renderer_handles_zero_tiny_fullscreen_hover_and_url_edit() {
    let mut renderer = ChromeRenderer::new();
    let theme = theme_by_id(ThemeId::SwissNocturne);
    let tab_ids = [1u64, 2, 3];
    let ws_ids = [1u64, 2, 3];

    // 0x0 returns empty slice safely.
    let layout_zero = compute_layout(0, 0, 1.0, false, false, None, &tab_ids, 0, &ws_ids);
    let state_zero = ChromeRenderState::sample(theme, &layout_zero);
    assert!(renderer.render_to_bgra(0, 0, &state_zero).is_empty());

    // Tiny sizes never panic.
    for (w, h) in [(1u32, 1u32), (16, 16), (64, 40)] {
        let layout = compute_layout(
            w as i32,
            h as i32,
            1.0,
            true,
            false,
            None,
            &tab_ids,
            0,
            &ws_ids,
        );
        let state = ChromeRenderState::sample(theme, &layout);
        let buf = renderer.render_to_bgra(w, h, &state);
        assert_eq!(buf.len(), (w * h * 4) as usize);
    }

    // Fullscreen with split view renders cleanly.
    let layout_fs = compute_layout(800, 600, 1.25, false, true, Some(0.45), &tab_ids, 0, &ws_ids);
    let state_fs = ChromeRenderState::sample(theme, &layout_fs);
    let buf_fs = renderer.render_to_bgra(800, 600, &state_fs);
    assert_eq!(buf_fs.len(), 800 * 600 * 4);

    // WinClose hover renders red #EF4444 in Win32 BGRA byte order [0x44, 0x44, 0xEF, 0xFF].
    let layout = compute_layout(1024, 640, 1.0, true, false, Some(0.5), &tab_ids, 0, &ws_ids);
    let mut hover_state = ChromeRenderState::sample(theme, &layout);
    hover_state.hovered_target = HitTarget::WinClose;
    hover_state.is_private = true;
    hover_state.adblock_paused_on_site = true;
    let buf_hover = renderer.render_to_bgra(1024, 640, &hover_state);
    let close_x = (layout.win_close_btn.x + 2) as usize;
    let close_y = (layout.win_close_btn.y + 2) as usize;
    let offset = (close_y * 1024 + close_x) * 4;
    assert_eq!(
        &buf_hover[offset..offset + 4],
        &[0x44, 0x44, 0xEF, 0xFF],
        "WinClose hover pixel must be #EF4444 in BGRA order"
    );

    // url_edit_active suppresses double-drawn URL text and draws accent focus ring.
    let mut normal_state = ChromeRenderState::sample(theme, &layout);
    normal_state.url_edit_active = false;
    let buf_normal = renderer.render_to_bgra(1024, 640, &normal_state).to_vec();

    let mut edit_state = ChromeRenderState::sample(theme, &layout);
    edit_state.url_edit_active = true;
    let buf_edit = renderer.render_to_bgra(1024, 640, &edit_state);
    assert_ne!(buf_normal.as_slice(), buf_edit);

    // Verify heavily scrolled tabs stay clipped inside tab_list_clip without panicking.
    let many_tabs: Vec<TabId> = (1..=30).collect();
    let layout_scroll =
        compute_layout(1024, 360, 1.0, true, false, None, &many_tabs, 120, &ws_ids);
    let state_scroll = ChromeRenderState::sample(theme, &layout_scroll);
    assert_eq!(
        renderer.render_to_bgra(1024, 360, &state_scroll).len(),
        1024 * 360 * 4
    );

    // Verify pub(crate) text helper clips cleanly across Left/Right alignment and out-of-bounds rects.
    let mut scratch = tiny_skia::Pixmap::new(64, 24).unwrap();
    scratch.fill(to_skia_color(theme.surface));
    let before = scratch.data().to_vec();
    renderer.draw_text_line(
        &mut scratch.as_mut(),
        "Şekerleme Tarifi — İstanbul",
        Rect::new(-10, 2, 100, 20),
        12.0,
        theme.fg,
        false,
        false,
        TextAlign::Left,
        Rect::new(4, 2, 48, 18),
    );
    assert_ne!(scratch.data(), before.as_slice());

    let mut scratch_right = tiny_skia::Pixmap::new(64, 24).unwrap();
    scratch_right.fill(to_skia_color(theme.surface));
    let before_right = scratch_right.data().to_vec();
    renderer.draw_text_line(
        &mut scratch_right.as_mut(),
        "42",
        Rect::new(4, 2, 56, 20),
        11.0,
        theme.fg,
        true,
        false,
        TextAlign::Right,
        Rect::new(4, 2, 56, 20),
    );
    assert_ne!(scratch_right.data(), before_right.as_slice());

    // Buffer reuse check: same dimensions work identically on repeat calls.
    assert_eq!(
        renderer.render_to_bgra(1024, 360, &state_scroll).len(),
        1024 * 360 * 4
    );
}

#[test]
fn shield_count_formatting_stays_compact() {
    assert_eq!(format_shield_count(0), "0");
    assert_eq!(format_shield_count(42), "42");
    assert_eq!(format_shield_count(999), "999");
    assert_eq!(format_shield_count(1_250), "1.2k");
    assert_eq!(format_shield_count(12_345), "12k");
    assert_eq!(format_shield_count(1_500_000), "1M");
    assert_eq!(format_shield_count(9_999_999), "9M");
    assert_eq!(format_shield_count(10_000_000), "9M+");
    assert_eq!(format_shield_count(u32::MAX), "9M+");
}

#[test]
fn regression_viewport_border_and_split_outline_render_outside_webview_rect() {
    let mut renderer = ChromeRenderer::new();
    let theme = theme_by_id(ThemeId::SwissNocturne);
    let tab_ids = [1u64, 2, 3];
    let ws_ids = [1u64, 2, 3];
    let layout = compute_layout(1280, 720, 1.0, true, false, Some(0.5), &tab_ids, 0, &ws_ids);
    let mut state = ChromeRenderState::sample(theme, &layout);
    state.split_focused_pane = Some(SplitPane::Left);
    let buf = renderer.render_to_bgra(1280, 720, &state);
    let px_at = |x: i32, y: i32| -> [u8; 4] {
        let off = (y as usize * 1280 + x as usize) * 4;
        [buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]
    };
    let to_bgra = |c: Color| -> [u8; 4] { [c.b, c.g, c.r, c.a] };

    let surface_bgra = to_bgra(theme.surface);
    let p = layout.primary_webview;
    let mid_x = p.x + p.w / 2;
    let mid_y = p.y + p.h / 2;

    // 1 px border outside all 4 edges must be painted in the 6 px gutter (not surface).
    assert_ne!(px_at(p.x - 1, mid_y), surface_bgra, "left border missing");
    assert_ne!(px_at(p.right(), mid_y), surface_bgra, "right border missing");
    assert_ne!(px_at(mid_x, p.y - 1), surface_bgra, "top border missing");
    assert_ne!(px_at(mid_x, p.bottom()), surface_bgra, "bottom border missing");

    // Focused Split View accent bar sits cleanly along the top edge of the pane header
    // (or directly above the viewport border when headers are collapsed).
    let indicator_y = if !layout.split_left_header.is_empty() {
        layout.split_left_header.y
    } else {
        p.y - 2
    };
    assert_eq!(
        px_at(mid_x, indicator_y),
        to_bgra(theme.accent),
        "focused split top indicator must sit outside viewport"
    );
}

#[test]
fn regression_shield_pill_renders_k_and_m_counts_in_widened_slot() {
    let mut renderer = ChromeRenderer::new();
    let theme = theme_by_id(ThemeId::SwissBlueprint);
    let tab_ids = [1u64, 2, 3];
    let ws_ids = [1u64, 2, 3];
    let layout = compute_layout(1280, 720, 1.0, true, false, None, &tab_ids, 0, &ws_ids);
    assert_eq!(layout.shield_btn.w, 58);

    let mut base_state = ChromeRenderState::sample(theme, &layout);
    base_state.shield_count = 0;
    let frame_0 = renderer.render_to_bgra(1280, 720, &base_state).to_vec();

    let mut k_state = ChromeRenderState::sample(theme, &layout);
    k_state.shield_count = 1_250;
    let frame_k = renderer.render_to_bgra(1280, 720, &k_state).to_vec();

    let mut m_state = ChromeRenderState::sample(theme, &layout);
    m_state.shield_count = 1_500_000;
    let frame_m = renderer.render_to_bgra(1280, 720, &m_state).to_vec();

    assert_ne!(frame_0, frame_k);
    assert_ne!(frame_k, frame_m);
}

#[test]
fn regression_blend_color_glyph_respects_premultiplied_vs_straight_rgba() {
    let clip = Rect::new(0, 0, 4, 4);
    #[derive(Debug)]
    #[allow(dead_code)]
    enum MockSource {
        ColorOutline(u16),
        ColorBitmap(u16),
        Outline,
    }
    assert!(is_color_outline_source(&MockSource::ColorOutline(0)));
    assert!(!is_color_outline_source(&MockSource::ColorBitmap(0)));
    assert!(!is_color_outline_source(&MockSource::Outline));

    // Premultiplied source: [128, 0, 0, 128] over opaque black should stay R=128 (no double premul!).
    let mut dst_premul = [0u8, 0, 0, 255];
    blend_color_glyph(&mut dst_premul, 1, 0, 0, 1, 1, &[128, 0, 0, 128], 255, true, clip);
    assert_eq!(dst_premul, [128, 0, 0, 255]);

    // Straight-RGBA bitmap source: [255, 0, 0, 128] over opaque black should premultiply to R=128.
    let mut dst_straight = [0u8, 0, 0, 255];
    blend_color_glyph(
        &mut dst_straight,
        1,
        0,
        0,
        1,
        1,
        &[255, 0, 0, 128],
        255,
        false,
        clip,
    );
    assert_eq!(dst_straight, [128, 0, 0, 255]);
}

#[test]
fn regression_partially_scrolled_tab_slides_cleanly_without_squishing() {
    let mut renderer = ChromeRenderer::new();
    let theme = theme_by_id(ThemeId::SwissNocturne);
    let tab_ids: Vec<TabId> = (1..=20).collect();
    let ws_ids = [1u64, 2, 3];

    // Unscrolled reference frame (tab 1 fully visible).
    let layout_full =
        compute_layout(1024, 360, 1.0, true, false, None, &tab_ids, 0, &ws_ids);
    let mut state_full = ChromeRenderState::sample(theme, &layout_full);
    state_full.active_tab_id = 1;
    let buf_full = renderer.render_to_bgra(1024, 360, &state_full).to_vec();

    // Scrolled by 17 px (half a 34 px tab row): tab 1 shows its bottom 17 px at clip.y.
    let layout_half =
        compute_layout(1024, 360, 1.0, true, false, None, &tab_ids, 17, &ws_ids);
    let mut state_half = ChromeRenderState::sample(theme, &layout_half);
    state_half.active_tab_id = 1;
    let buf_half = renderer.render_to_bgra(1024, 360, &state_half).to_vec();

    let clip = layout_half.tab_list_clip;
    let row_bytes = clip.w as usize * 4;
    // Compare bottom 17 rows of full tab 1 against top 17 rows of scrolled tab_list_clip.
    for dy in 0..17i32 {
        let full_y = (clip.y + 17 + dy) as usize;
        let half_y = (clip.y + dy) as usize;
        let full_off = (full_y * 1024 + clip.x as usize) * 4;
        let half_off = (half_y * 1024 + clip.x as usize) * 4;
        assert_eq!(
            &buf_half[half_off..half_off + row_bytes],
            &buf_full[full_off..full_off + row_bytes],
            "scrolled tab row dy={dy} squished/shifted instead of sliding"
        );
    }

    // Above clip.y inside left_rail must remain untouched paper base_bg color (no bleed).
    let rail_bgra = [theme.bg.b, theme.bg.g, theme.bg.r, 255];
    let above_y = (clip.y - 1) as usize;
    for x in clip.x..clip.right() {
        let off = (above_y * 1024 + x as usize) * 4;
        assert_eq!(&buf_half[off..off + 4], &rail_bgra);
    }
}

#[test]
fn regression_split_state_unified_with_layout_and_font_size_clamps() {
    let mut renderer = ChromeRenderer::new();
    let theme = theme_by_id(ThemeId::SwissNewsprint);
    let tab_ids = [1u64, 2, 3];
    let ws_ids = [1u64, 2, 3];
    let layout_single =
        compute_layout(1024, 640, 1.0, true, false, None, &tab_ids, 0, &ws_ids);

    let mut s_none = ChromeRenderState::sample(theme, &layout_single);
    s_none.split_focused_pane = None;
    let frame_none = renderer.render_to_bgra(1024, 640, &s_none).to_vec();

    let mut s_stale_split = ChromeRenderState::sample(theme, &layout_single);
    s_stale_split.split_focused_pane = Some(SplitPane::Left);
    let frame_stale = renderer.render_to_bgra(1024, 640, &s_stale_split);

    assert_eq!(
        frame_none.as_slice(),
        frame_stale,
        "stale split_focused_pane with secondary_webview=None must not highlight SplitToggle or split tabs"
    );

    // Extreme/non-finite font sizes clamp safely to 6.0..=256.0 without panicking.
    let mut scratch = tiny_skia::Pixmap::new(64, 32).unwrap();
    let rect = Rect::new(0, 0, 64, 32);
    for size in [0.0f32, -10.0, f32::NAN, f32::INFINITY, 10_000.0] {
        renderer.draw_text_line(
            &mut scratch.as_mut(),
            "Test",
            rect,
            size,
            theme.fg,
            false,
            false,
            TextAlign::Left,
            rect,
        );
    }
}

fn encode_test_png(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut img = image::RgbaImage::new(width, height);
    for px in img.pixels_mut() {
        *px = image::Rgba(rgba);
    }
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .expect("encode test PNG");
    out
}

#[test]
fn decode_favicon_pixmap_validates_limits_resizes_and_premultiplies() {
    let png = encode_test_png(64, 64, [0xFF, 0x00, 0x80, 0x80]);
    let pm = decode_favicon_pixmap(&png, 16).expect("valid PNG should decode");
    assert_eq!((pm.width(), pm.height()), (16, 16));
    for px in pm.pixels() {
        assert!(px.red() <= px.alpha());
        assert!(px.green() <= px.alpha());
        assert!(px.blue() <= px.alpha());
    }
    let center = pm.pixel(8, 8).unwrap();
    assert_eq!(center.alpha(), 0x80);
    assert_eq!(center.red(), 0x80);
    assert_eq!(center.green(), 0x00);

    // Reject oversized PNG (> 512px), corrupt bytes, empty bytes, and 0 target size.
    let oversized = encode_test_png(513, 16, [0xFF, 0x00, 0x00, 0xFF]);
    assert!(decode_favicon_pixmap(&oversized, 16).is_none());
    assert!(decode_favicon_pixmap(b"not a png", 16).is_none());
    assert!(decode_favicon_pixmap(b"", 16).is_none());
    assert!(decode_favicon_pixmap(&png, 0).is_none());
}

#[test]
fn home_button_real_favicon_and_workspace_icons_render_properly() {
    let mut renderer = ChromeRenderer::new();
    let theme = theme_by_id(ThemeId::SwissNocturne);
    let tab_ids = [1u64, 2, 3];
    let ws_ids = [1u64, 2, 3];
    let layout = compute_layout(1024, 640, 1.0, false, false, None, &tab_ids, 0, &ws_ids);

    // Home button renders and responds to hover.
    let base_state = ChromeRenderState::sample(theme, &layout);
    let base_buf = renderer.render_to_bgra(1024, 640, &base_state).to_vec();
    let mut home_hover = ChromeRenderState::sample(theme, &layout);
    home_hover.hovered_target = HitTarget::Home;
    let hover_buf = renderer.render_to_bgra(1024, 640, &home_hover).to_vec();
    let mut home_diff = 0usize;
    for y in layout.home_btn.y..layout.home_btn.bottom() {
        for x in layout.home_btn.x..layout.home_btn.right() {
            let off = (y as usize * 1024 + x as usize) * 4;
            if base_buf[off..off + 4] != hover_buf[off..off + 4] {
                home_diff += 1;
            }
        }
    }
    assert!(home_diff > 0, "hovering Home button must repaint its rect");

    // Real bright magenta favicon renders visibly on tab 1 and dims on sleeping tab 3.
    let fav_png = encode_test_png(32, 32, [0xFF, 0x00, 0xFF, 0xFF]);
    let fav_pm = decode_favicon_pixmap(&fav_png, 15).expect("favicon pixmap");
    let mut fav_map = HashMap::new();
    fav_map.insert(1u64, fav_pm.clone());
    fav_map.insert(2u64, fav_pm.clone()); // pinned + playing_audio keeps favicon visible!
    fav_map.insert(3u64, fav_pm);

    let mut fav_state = ChromeRenderState::sample(theme, &layout);
    fav_state.tab_favicons = &fav_map;
    let fav_buf = renderer.render_to_bgra(1024, 640, &fav_state).to_vec();

    let count_magenta_in_tab = |buf: &[u8], tab_r: Rect| -> usize {
        let mut count = 0usize;
        for y in tab_r.y..tab_r.bottom() {
            for x in tab_r.x..tab_r.right() {
                let off = (y as usize * 1024 + x as usize) * 4;
                let [b, g, r, _] = [buf[off], buf[off + 1], buf[off + 2], buf[off + 3]];
                if r > 200 && b > 200 && g < 60 {
                    count += 1;
                }
            }
        }
        count
    };
    assert!(
        count_magenta_in_tab(&fav_buf, layout.tab_rects[0].1) > 40,
        "active tab must display real favicon"
    );
    assert!(
        count_magenta_in_tab(&fav_buf, layout.tab_rects[1].1) > 40,
        "pinned/audio tab must keep real favicon visible"
    );
    assert_eq!(
        count_magenta_in_tab(&fav_buf, layout.tab_rects[2].1),
        0,
        "sleeping tab favicon must be dimmed at 50% opacity"
    );

    // Workspace icon mapping check.
    assert_eq!(workspace_icon("Genel"), IconId::WsGeneral);
    assert_eq!(workspace_icon("Video / Flow"), IconId::WsVideo);
    assert_eq!(workspace_icon("VİDEO"), IconId::WsVideo);
    assert_eq!(workspace_icon("Medya"), IconId::WsVideo);
    assert_eq!(workspace_icon("Oyun"), IconId::WsGame);
    assert_eq!(workspace_icon("Game Lab"), IconId::WsGame);
    assert_eq!(workspace_icon("Araştırma"), IconId::WsGeneral);
    assert_eq!(short_workspace_label("Video / Flow"), "Video");

    // anvil://home tab renders Home icon instead of favicon.
    let home_tabs = vec![TabState {
        id: 1,
        url: HOME_PAGE_URL.to_string(),
        title: "Anasayfa".to_string(),
        history: NavHistory::new(HOME_PAGE_URL),
        pinned: false,
        playing_audio: false,
        active_download: false,
        blocked_count: 0,
        scroll_y: 0.0,
        zoom_factor: 1.0,
        preview_path: None,
        favicon_path: None,
        muted: false,
        is_loading: false,
        tls_valid: None,
        crashed: false,
        form_dirty: false,
        lifecycle: TabLifecycleState::Active,
        last_active_epoch_ms: 1,
        group_id: None,
    }];
    let mut home_tab_state = ChromeRenderState::sample(theme, &layout);
    home_tab_state.tabs = &home_tabs;
    home_tab_state.tab_favicons = &fav_map;
    let home_tab_buf = renderer.render_to_bgra(1024, 640, &home_tab_state);
    assert_eq!(
        count_magenta_in_tab(home_tab_buf, layout.tab_rects[0].1),
        0,
        "anvil://home tab must show Home icon instead of favicon"
    );
}

#[test]
fn top_tabs_and_password_key_button_render_for_all_eight_themes() {
    use crate::config::TabBarPosition;
    use crate::ui::layout::{compute_layout_with_options, LayoutOptions};

    let mut renderer = ChromeRenderer::new();
    let tab_ids = [1u64, 2, 3];
    let ws_ids = [1u64, 2, 3];
    let opts = LayoutOptions {
        tab_bar_position: TabBarPosition::Top,
        show_home_button: true,
        show_ram_pill: true,
        show_workspaces: true,
        show_passwords_btn: true,
        ..LayoutOptions::default()
    };
    let layout = compute_layout_with_options(
        1280,
        720,
        1.0,
        false,
        false,
        Some(0.5),
        &tab_ids,
        0,
        &ws_ids,
        opts.clone(),
    );
    assert!(layout.is_top_tabs);

    let fav_png = encode_test_png(32, 32, [0xFF, 0x00, 0xFF, 0xFF]);
    let fav_pm = decode_favicon_pixmap(&fav_png, 14).unwrap();
    let mut fav_map = HashMap::new();
    fav_map.insert(1u64, fav_pm);

    for theme in all_themes() {
        let mut state = ChromeRenderState::sample(theme, &layout);
        state.tab_favicons = &fav_map;
        state.password_match_count = 2;
        let buf = renderer.render_to_bgra(1280, 720, &state);
        assert_eq!(buf.len(), 1280 * 720 * 4);
        let mut unique_colors = HashSet::new();
        for px in buf.as_chunks::<4>().0 {
            assert_eq!(px[3], 255);
            unique_colors.insert((px[0], px[1], px[2]));
        }
        assert!(
            unique_colors.len() >= 16,
            "top tabs rendered too few colors for {}",
            theme.name
        );
    }

    // Verify password badge visibly changes passwords_btn pixels vs count=0.
    let theme = theme_by_id(ThemeId::SwissInk);
    let mut s0 = ChromeRenderState::sample(theme, &layout);
    s0.password_match_count = 0;
    let b0 = renderer.render_to_bgra(1280, 720, &s0).to_vec();

    let mut s3 = ChromeRenderState::sample(theme, &layout);
    s3.password_match_count = 3;
    let b3 = renderer.render_to_bgra(1280, 720, &s3);

    let mut diff = 0usize;
    for y in layout.passwords_btn.y..layout.passwords_btn.bottom() {
        for x in layout.passwords_btn.x..layout.passwords_btn.right() {
            let off = (y as usize * 1280 + x as usize) * 4;
            if b0[off..off + 4] != b3[off..off + 4] {
                diff += 1;
            }
        }
    }
    assert!(diff > 0, "password_match_count > 0 must highlight key button");

    // Verify top tabs overflow scroll renders cleanly without panicking.
    let many: Vec<TabId> = (1..=20).collect();
    let scroll_layout = compute_layout_with_options(
        900,
        600,
        1.25,
        false,
        false,
        None,
        &many,
        180,
        &ws_ids,
        opts,
    );
    let scroll_state = ChromeRenderState::sample(theme, &scroll_layout);
    assert_eq!(
        renderer.render_to_bgra(900, 600, &scroll_state).len(),
        900 * 600 * 4
    );
}

#[test]
fn sunset_glass_renders_sheen_glow_and_halo_while_swiss_stays_crisp_opaque() {
    let mut renderer = ChromeRenderer::new();
    let tab_ids = [1u64, 2, 3];
    let ws_ids = [1u64, 2, 3];
    let layout = compute_layout(1280, 720, 1.0, false, false, None, &tab_ids, 0, &ws_ids);

    for tid in [
        ThemeId::SunsetGlass,
        ThemeId::DawnApricotGlass,
        ThemeId::VelvetEspressoGlass,
        ThemeId::DuskSplitGlass,
    ] {
        let theme = theme_by_id(tid);
        assert!(theme.uses_mica);
        let mut rest = ChromeRenderState::sample(theme, &layout);
        rest.url_edit_active = false;
        let rest_buf = renderer.render_to_bgra(1280, 720, &rest).to_vec();

        // Left rail vertical gradient + radial ambient glow means top & bottom empty rail rows differ.
        let sample_x = (layout.left_rail.x + 12) as usize;
        let top_y = (layout.left_rail.y + 4) as usize;
        let bot_y = (layout.tab_list_clip.bottom() - 8) as usize;
        let px = |buf: &[u8], x: usize, y: usize| {
            let o = (y * 1280 + x) * 4;
            [buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]
        };
        assert_ne!(
            px(&rest_buf, sample_x, top_y),
            px(&rest_buf, sample_x, bot_y),
            "{} left rail must show glass sheen / ambient glow modulation",
            theme.name
        );

        // Focused URL box draws a 2-ring outer halo outside `url_box` inside `top_bar`.
        let mut focused = ChromeRenderState::sample(theme, &layout);
        focused.url_edit_active = true;
        let focused_buf = renderer.render_to_bgra(1280, 720, &focused);
        let halo_x = (layout.url_box.x + layout.url_box.w / 2) as usize;
        let halo_y = (layout.url_box.y - 2) as usize;
        assert_ne!(
            px(&rest_buf, halo_x, halo_y),
            px(focused_buf, halo_x, halo_y),
            "{} url_edit_active must paint outer luminous accent halo",
            theme.name
        );
    }

    // D1 Swiss Editorial has zero glow/sheen (top & bottom empty left rail match flat paper base_bg)
    // and zero outer halo blur outside url_box on focus.
    let swiss = theme_by_id(ThemeId::SwissInk);
    assert!(swiss.is_swiss());
    let mut s_rest = ChromeRenderState::sample(swiss, &layout);
    s_rest.url_edit_active = false;
    let s_rest_buf = renderer.render_to_bgra(1280, 720, &s_rest).to_vec();
    let sample_x = (layout.left_rail.x + 12) as usize;
    let top_y = (layout.left_rail.y + 4) as usize;
    let bot_y = (layout.tab_list_clip.bottom() - 8) as usize;
    let px = |buf: &[u8], x: usize, y: usize| {
        let o = (y * 1280 + x) * 4;
        [buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]
    };
    assert_eq!(px(&s_rest_buf, sample_x, top_y), [swiss.bg.b, swiss.bg.g, swiss.bg.r, 255]);
    assert_eq!(px(&s_rest_buf, sample_x, bot_y), [swiss.bg.b, swiss.bg.g, swiss.bg.r, 255]);
    let mut s_foc = ChromeRenderState::sample(swiss, &layout);
    s_foc.url_edit_active = true;
    let s_foc_buf = renderer.render_to_bgra(1280, 720, &s_foc);
    let halo_x = (layout.url_box.x + layout.url_box.w / 2) as usize;
    let halo_y = (layout.url_box.y - 2) as usize;
    assert_eq!(
        px(&s_rest_buf, halo_x, halo_y),
        px(s_foc_buf, halo_x, halo_y),
        "Swiss Editorial URL focus must use crisp border only, no outer glow halo"
    );
}

#[test]
fn chrome_motion_snapshot_modulates_hover_focus_indicator_and_labels() {
    let mut renderer = ChromeRenderer::new();
    let theme = theme_by_id(ThemeId::SunsetGlass);
    let tab_ids = [1u64, 2, 3];
    let ws_ids = [1u64, 2, 3];
    let layout = compute_layout(1280, 720, 1.0, true, false, None, &tab_ids, 0, &ws_ids);

    // Gliding active tab indicator moves accent bar vertically to requested center Y.
    let mut glide = ChromeRenderState::sample(theme, &layout);
    glide.active_tab_id = 1;
    glide.motion.active_tab_indicator_pos = Some((layout.tab_rects[2].1.y + 17) as f32);
    let glide_buf = renderer.render_to_bgra(1280, 720, &glide).to_vec();
    let px = |buf: &[u8], x: i32, y: i32| {
        let o = (y as usize * 1280 + x as usize) * 4;
        [buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]
    };
    let bar_x = layout.tab_list_clip.x + 1;
    let bar_y_tab3 = layout.tab_rects[2].1.y + 17;
    assert_eq!(
        px(&glide_buf, bar_x, bar_y_tab3),
        [theme.accent.b, theme.accent.g, theme.accent.r, 255]
    );

    // Hover alpha modulates hovered button pixels smoothly between 0.0 and 1.0.
    let mut h0 = ChromeRenderState::sample(theme, &layout);
    h0.hovered_target = HitTarget::Reload;
    h0.motion.hover_alpha = 0.0;
    let b_h0 = renderer.render_to_bgra(1280, 720, &h0).to_vec();

    let mut h1 = ChromeRenderState::sample(theme, &layout);
    h1.hovered_target = HitTarget::Reload;
    h1.motion.hover_alpha = 1.0;
    let b_h1 = renderer.render_to_bgra(1280, 720, &h1).to_vec();
    assert_ne!(b_h0, b_h1);

    // Sidebar label alpha = 0 hides expanded tab titles cleanly.
    let mut l0 = ChromeRenderState::sample(theme, &layout);
    l0.motion.sidebar_label_alpha = 0.0;
    let b_l0 = renderer.render_to_bgra(1280, 720, &l0).to_vec();
    let mut l1 = ChromeRenderState::sample(theme, &layout);
    l1.motion.sidebar_label_alpha = 1.0;
    let b_l1 = renderer.render_to_bgra(1280, 720, &l1).to_vec();
    assert_ne!(b_l0, b_l1);

    // Mid URL focus alpha renders softer halo than full 1.0.
    let mut f_mid = ChromeRenderState::sample(theme, &layout);
    f_mid.url_edit_active = true;
    f_mid.motion.url_focus_alpha = 0.35;
    let b_fmid = renderer.render_to_bgra(1280, 720, &f_mid).to_vec();
    let mut f_full = ChromeRenderState::sample(theme, &layout);
    f_full.url_edit_active = true;
    f_full.motion.url_focus_alpha = 1.0;
    let b_ffull = renderer.render_to_bgra(1280, 720, &f_full).to_vec();
    let hx = layout.url_box.x + layout.url_box.w / 2;
    let hy = layout.url_box.y - 2;
    assert_ne!(px(&b_fmid, hx, hy), px(&b_ffull, hx, hy));
}

#[test]
fn wave3_text_cache_glass_alpha_and_new_chrome_indicators() {
    use crate::ui::layout::{compute_layout_with_options, LayoutOptions};

    assert_eq!(tab_favicon_slot_px(1.0), 16);
    assert_eq!(tab_favicon_slot_px(1.5), 24);
    assert_eq!(tab_favicon_slot_px(0.5), 16);

    let mut renderer = ChromeRenderer::new();
    let tab_ids = [1u64, 2, 3];
    let ws_ids = [1u64, 2, 3];
    let opts = LayoutOptions {
        show_zoom_pill: true,
        show_downloads_btn: true,
        show_game_mode_btn: true,
        show_passwords_btn: true,
        audio_tab_ids: vec![2],
        pinned_tab_ids: vec![2],
        ..LayoutOptions::default()
    };
    let layout = compute_layout_with_options(
        1440,
        800,
        1.0,
        true,
        false,
        Some(0.5),
        &tab_ids,
        0,
        &ws_ids,
        opts,
    );

    // Text shaping cache hits on repeated draw and respects MAX_TEXT_CACHE_ENTRIES cap.
    let theme = theme_by_id(ThemeId::SunsetGlass);
    let mut s = ChromeRenderState::sample(theme, &layout);
    let _ = renderer.render_to_bgra(1440, 800, &s);
    let misses_after_first = renderer.text.borrow().cache_misses;
    let hits_before_second = renderer.text.borrow().cache_hits;
    let _ = renderer.render_to_bgra(1440, 800, &s);
    assert!(
        renderer.text.borrow().cache_hits > hits_before_second,
        "expected text cache hits on second frame"
    );
    assert_eq!(renderer.text.borrow().cache_misses, misses_after_first);
    assert!(renderer.text.borrow().cache.len() <= MAX_TEXT_CACHE_ENTRIES);

    let mut scratch = tiny_skia::Pixmap::new(80, 24).unwrap();
    let tr = Rect::new(0, 0, 80, 24);
    for i in 0..(MAX_TEXT_CACHE_ENTRIES + 32) {
        renderer.draw_text_line(
            &mut scratch.as_mut(),
            &format!("CacheTest{i}"),
            tr,
            11.0,
            theme.fg,
            false,
            false,
            TextAlign::Left,
            tr,
        );
    }
    assert!(renderer.text.borrow().cache.len() <= MAX_TEXT_CACHE_ENTRIES);

    // Real Windows 11 translucent glass alpha on chrome while webview stays opaque (255).
    s.transparent_glass_backdrop = true;
    let glass_dark = renderer.render_to_bgra(1440, 800, &s).to_vec();
    let top_gap_x = layout.home_btn.right() + 2;
    let top_gap_y = layout.top_bar.y + 4;
    assert_eq!(glass_dark[((top_gap_y as usize * 1440 + top_gap_x as usize) * 4) + 3], 188);
    let vp_cx = layout.primary_webview.x + layout.primary_webview.w / 2;
    let vp_cy = layout.primary_webview.y + layout.primary_webview.h / 2;
    assert_eq!(glass_dark[((vp_cy as usize * 1440 + vp_cx as usize) * 4) + 3], 255);

    let light_glass = theme_by_id(ThemeId::DawnApricotGlass);
    let mut s_light = ChromeRenderState::sample(light_glass, &layout);
    s_light.transparent_glass_backdrop = true;
    let glass_light = renderer.render_to_bgra(1440, 800, &s_light).to_vec();
    assert_eq!(glass_light[((top_gap_y as usize * 1440 + top_gap_x as usize) * 4) + 3], 216);

    // Indicators: loading bar + Stop icon, TLS red lock, disabled Back/Forward, hover link pill,
    // Zoom pill, Downloads progress, Game mode active, split headers, muted audio tab.
    let base = renderer.render_to_bgra(1440, 800, &ChromeRenderState::sample(theme, &layout)).to_vec();
    let mut tabs_muted = sample_tabs().to_vec();
    tabs_muted[1].muted = true;
    let mut ind = ChromeRenderState::sample(theme, &layout);
    ind.tabs = &tabs_muted;
    ind.can_go_back = false;
    ind.can_go_forward = false;
    ind.is_loading = true;
    ind.loading_progress = 0.6;
    ind.tls_error = true;
    ind.status_text = "https://doc.rust-lang.org/std/";
    ind.zoom_percent = 125;
    ind.active_downloads_count = 2;
    ind.download_progress_pct = Some(65);
    ind.game_flow_mode = true;
    ind.split_titles = Some(("Sol Sekme", "Sağ Sekme"));
    let ind_buf = renderer.render_to_bgra(1440, 800, &ind).to_vec();

    let rect_differs = |r: Rect| -> bool {
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                let o = (y as usize * 1440 + x as usize) * 4;
                if base[o..o + 4] != ind_buf[o..o + 4] {
                    return true;
                }
            }
        }
        false
    };
    assert!(rect_differs(layout.back_btn), "disabled back btn must dim");
    assert!(rect_differs(layout.reload_btn), "loading must show Stop icon");
    assert!(rect_differs(layout.url_box), "tls_error must tint lock red");
    assert!(rect_differs(layout.zoom_btn), "zoom_percent != 100 must render differently");
    assert!(rect_differs(layout.downloads_btn), "active downloads must render progress/badge");
    assert!(rect_differs(layout.game_mode_btn), "game_flow_mode must highlight bolt");
    assert!(rect_differs(layout.split_left_header), "split_titles must render pane title");
    let &(_, mute_r) = layout.tab_mute_rects.iter().find(|&&(id, _)| id == 2).unwrap();
    assert!(rect_differs(mute_r), "muted tab must render red mute icon");
    let bottom_left_vp = Rect::new(
        layout.primary_webview.x,
        layout.primary_webview.bottom() - 40,
        240,
        40,
    );
    assert!(
        !rect_differs(bottom_left_vp),
        "status_text must not render occluded inside primary_webview (rendered by floating status_hwnd)"
    );
}

#[test]
fn url_bookmark_star_renders_muted_accent_and_hover_states() {
    use crate::ui::layout::{compute_layout_with_options, LayoutOptions};

    let mut renderer = ChromeRenderer::new();
    let theme = theme_by_id(ThemeId::SunsetGlass);
    let layout = compute_layout_with_options(
        1280,
        720,
        1.0,
        false,
        false,
        None,
        &[1],
        0,
        &[1],
        LayoutOptions {
            show_bookmark_star: true,
            ..LayoutOptions::default()
        },
    );
    assert!(!layout.url_bookmark_btn.is_empty());

    let mut s_un = ChromeRenderState::sample(theme, &layout);
    s_un.is_bookmarked = false;
    let b_un = renderer.render_to_bgra(1280, 720, &s_un).to_vec();

    let mut s_bm = ChromeRenderState::sample(theme, &layout);
    s_bm.is_bookmarked = true;
    let b_bm = renderer.render_to_bgra(1280, 720, &s_bm).to_vec();

    let mut s_hov = ChromeRenderState::sample(theme, &layout);
    s_hov.is_bookmarked = false;
    s_hov.hovered_target = HitTarget::UrlBookmark;
    let b_hov = renderer.render_to_bgra(1280, 720, &s_hov).to_vec();

    let star_differs = |a: &[u8], b: &[u8]| -> bool {
        let r = layout.url_bookmark_btn;
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                let o = (y as usize * 1280 + x as usize) * 4;
                if a[o..o + 4] != b[o..o + 4] {
                    return true;
                }
            }
        }
        false
    };
    assert!(star_differs(&b_un, &b_bm), "bookmarked star must tint with accent");
    assert!(star_differs(&b_un, &b_hov), "hovered star must paint hover pill");
}

#[test]
fn wave3b_renderer_caption_restore_split_focus_tls_warn_private_and_pinned() {
    use crate::config::TabBarPosition;
    use crate::ui::layout::{compute_layout_with_options, LayoutOptions};

    let mut renderer = ChromeRenderer::new();
    let theme = theme_by_id(ThemeId::SunsetGlass);
    let tab_ids = [1u64, 2, 3];
    let ws_ids = [1u64, 2, 3];

    // 1. WinMax vs WinRestore icon change when is_maximized flips (both Left Rail and Top Tabs).
    for pos in [TabBarPosition::Left, TabBarPosition::Top] {
        let l = compute_layout_with_options(
            1280,
            720,
            1.0,
            true,
            false,
            Some(0.5),
            &tab_ids,
            0,
            &ws_ids,
            LayoutOptions {
                tab_bar_position: pos,
                pinned_tab_ids: vec![2],
                audio_tab_ids: vec![2],
                ..LayoutOptions::default()
            },
        );
        let mut s_norm = ChromeRenderState::sample(theme, &l);
        s_norm.is_maximized = false;
        let b_norm = renderer.render_to_bgra(1280, 720, &s_norm).to_vec();

        let mut s_max = ChromeRenderState::sample(theme, &l);
        s_max.is_maximized = true;
        let b_max = renderer.render_to_bgra(1280, 720, &s_max).to_vec();
        let mut diff = 0usize;
        for y in l.win_max_btn.y..l.win_max_btn.bottom() {
            for x in l.win_max_btn.x..l.win_max_btn.right() {
                let o = (y as usize * 1280 + x as usize) * 4;
                if b_norm[o..o + 4] != b_max[o..o + 4] {
                    diff += 1;
                }
            }
        }
        assert!(diff > 0, "is_maximized must switch WinMax to WinRestore in {pos:?}");
    }

    // 2. TLS warning badge, insecure HTTP badge, placeholder muted tint, fade-out loading bar, and narrow private mode.
    let layout = compute_layout(1280, 720, 1.0, true, false, None, &tab_ids, 0, &ws_ids);
    let base_buf = renderer
        .render_to_bgra(1280, 720, &ChromeRenderState::sample(theme, &layout))
        .to_vec();

    let mut http_s = ChromeRenderState::sample(theme, &layout);
    http_s.is_https = false;
    http_s.is_insecure_http = true;
    http_s.url_display = "http://insecure.example/login";
    let http_buf = renderer.render_to_bgra(1280, 720, &http_s).to_vec();
    assert_ne!(base_buf, http_buf);

    let mut tls_s = ChromeRenderState::sample(theme, &layout);
    tls_s.tls_error = true;
    let tls_buf = renderer.render_to_bgra(1280, 720, &tls_s).to_vec();
    assert_ne!(base_buf, tls_buf);

    let mut ph_s = ChromeRenderState::sample(theme, &layout);
    ph_s.is_https = false;
    ph_s.url_display = URL_PLACEHOLDER_DISPLAY;
    let ph_buf = renderer.render_to_bgra(1280, 720, &ph_s).to_vec();
    assert_ne!(base_buf, ph_buf);

    let mut fade_s = ChromeRenderState::sample(theme, &layout);
    fade_s.is_loading = false;
    fade_s.loading_progress = 1.0;
    fade_s.loading_bar_alpha = 0.5;
    let fade_buf = renderer.render_to_bgra(1280, 720, &fade_s).to_vec();
    assert_ne!(base_buf, fade_buf, "completion fade bar must paint even after is_loading=false");

    // Narrow window (< 170px url_box) still distinguishes private mode visually.
    let narrow_l = compute_layout(460, 420, 1.0, false, false, None, &tab_ids, 0, &ws_ids);
    assert!(narrow_l.url_box.w < 170);
    let n_normal = renderer
        .render_to_bgra(460, 420, &ChromeRenderState::sample(theme, &narrow_l))
        .to_vec();
    let mut n_priv_s = ChromeRenderState::sample(theme, &narrow_l);
    n_priv_s.is_private = true;
    let n_priv = renderer.render_to_bgra(460, 420, &n_priv_s).to_vec();
    assert_ne!(n_normal, n_priv, "private mode must stay visible when url_box < 170px");

    // 3. Gliding indicator scrolled completely offscreen does not clamp onto neighboring tabs.
    let many: Vec<TabId> = (1..=20).collect();
    let ov_l = compute_layout(1024, 360, 1.0, true, false, None, &many, 0, &ws_ids);
    let mut off_s = ChromeRenderState::sample(theme, &ov_l);
    off_s.active_tab_id = 1;
    off_s.motion.active_tab_indicator_pos = Some((ov_l.tab_list_clip.bottom() + 200) as f32);
    let off_buf = renderer.render_to_bgra(1024, 360, &off_s).to_vec();
    let px = |buf: &[u8], x: i32, y: i32| {
        let o = (y as usize * 1024 + x as usize) * 4;
        [buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]
    };
    let bar_x = ov_l.tab_list_clip.x + 1;
    let near_bot = ov_l.tab_list_clip.bottom() - 4;
    assert_ne!(
        px(&off_buf, bar_x, near_bot),
        [theme.accent.b, theme.accent.g, theme.accent.r, 255],
        "offscreen gliding indicator must be skipped instead of clamped onto bottom tab"
    );
}

#[test]
fn dirty_rect_render_matches_full_frame_pixels_across_chrome_strips() {
    let tab_ids = [1u64, 2, 3];
    let ws_ids = [1u64, 2, 3];
    let layout = compute_layout(1024, 640, 1.0, true, false, None, &tab_ids, 0, &ws_ids);

    for (theme_id, transparent_glass) in [
        (ThemeId::SunsetGlass, true),
        (ThemeId::SwissNocturne, false),
    ] {
        let theme = theme_by_id(theme_id);
        let mut full_r = ChromeRenderer::new();
        let mut dirty_r = ChromeRenderer::new();

        let mut base = ChromeRenderState::sample(theme, &layout);
        base.transparent_glass_backdrop = transparent_glass;
        base.shield_count = 5;
        let _ = dirty_r.render_to_bgra(1024, 640, &base);

        // Update shield count & loading progress and repaint ONLY top_bar via render_dirty_to_bgra.
        let mut updated = ChromeRenderState::sample(theme, &layout);
        updated.transparent_glass_backdrop = transparent_glass;
        updated.shield_count = 99;
        updated.is_loading = true;
        updated.loading_progress = 0.65;
        updated.loading_bar_alpha = 1.0;

        let expected = full_r.render_to_bgra(1024, 640, &updated).to_vec();
        let partial = dirty_r.render_dirty_to_bgra(1024, 640, &updated, layout.top_bar);

        let tb = layout.top_bar;
        for y in tb.y..tb.bottom() {
            let row_start = (y as usize * 1024 + tb.x as usize) * 4;
            let row_end = row_start + tb.w as usize * 4;
            assert_eq!(
                &partial[row_start..row_end],
                &expected[row_start..row_end],
                "dirty top_bar row {y} diverged for {:?} (glass={transparent_glass})",
                theme_id
            );
        }
    }
}

#[test]
fn bookmarks_bar_renders_cleanly_across_all_eight_themes_empty_and_overflow() {
    use crate::config::TabBarPosition;
    use crate::ui::layout::{
        bookmark_chip_logical_width, compute_layout_with_options, LayoutOptions,
    };

    let mut renderer = ChromeRenderer::new();
    let tab_ids = [1u64, 2, 3];
    let ws_ids = [1u64, 2, 3];
    let sample_bookmarks: Vec<BookmarkBarSlot> = (0..18)
        .map(|i| {
            BookmarkBarSlot::Item(crate::storage::Bookmark {
                id: i as i64 + 1,
                url: format!("https://site{i}.example.com/"),
                title: format!("Yer İmi #{i} — İstanbul"),
                group_name: "Genel".to_string(),
                created_ms: 1000 + i as i64,
            })
        })
        .collect();
    let widths: Vec<i32> = sample_bookmarks
        .iter()
        .map(|slot| match slot {
            BookmarkBarSlot::Item(b) => bookmark_chip_logical_width(&b.title),
            BookmarkBarSlot::Folder { group_name, .. } => {
                crate::ui::layout::bookmark_folder_chip_logical_width(group_name)
            }
        })
        .collect();

    for pos in [TabBarPosition::Left, TabBarPosition::Top] {
        // 1. Empty bookmarks bar across all 8 themes.
        let layout_empty = compute_layout_with_options(
            1024,
            640,
            1.0,
            true,
            false,
            None,
            &tab_ids,
            0,
            &ws_ids,
            LayoutOptions {
                tab_bar_position: pos,
                show_bookmarks_bar: true,
                bookmark_bar_widths_logical: Vec::new(),
                ..LayoutOptions::default()
            },
        );
        assert!(!layout_empty.bookmarks_bar.is_empty());

        // 2. Overflowing bookmarks bar across all 8 themes.
        let layout_ov = compute_layout_with_options(
            1024,
            640,
            1.0,
            false,
            false,
            None,
            &tab_ids,
            0,
            &ws_ids,
            LayoutOptions {
                tab_bar_position: pos,
                show_bookmarks_bar: true,
                bookmark_bar_widths_logical: widths.clone(),
                ..LayoutOptions::default()
            },
        );
        assert!(!layout_ov.bookmark_bar_items.is_empty());
        assert!(!layout_ov.bookmarks_bar_overflow.is_empty());

        for theme in all_themes() {
            let empty_state = ChromeRenderState::sample(theme, &layout_empty);
            let buf_empty = renderer.render_to_bgra(1024, 640, &empty_state).to_vec();
            assert_eq!(buf_empty.len(), 1024 * 640 * 4);

            let mut full_state = ChromeRenderState::sample(theme, &layout_ov);
            full_state.bookmark_bar_entries = &sample_bookmarks;
            let buf_full = renderer.render_to_bgra(1024, 640, &full_state).to_vec();

            let mut hov_state = ChromeRenderState::sample(theme, &layout_ov);
            hov_state.bookmark_bar_entries = &sample_bookmarks;
            hov_state.hovered_target = HitTarget::BookmarkBarItem(0);
            let buf_hov = renderer
                .render_dirty_to_bgra(1024, 640, &hov_state, layout_ov.bookmarks_bar)
                .to_vec();

            let bar = layout_ov.bookmarks_bar;
            let bar_differs = |a: &[u8], b: &[u8]| -> bool {
                for y in bar.y..bar.bottom() {
                    let s = (y as usize * 1024 + bar.x as usize) * 4;
                    let e = s + bar.w as usize * 4;
                    if a[s..e] != b[s..e] {
                        return true;
                    }
                }
                false
            };
            assert!(
                bar_differs(&buf_empty, &buf_full),
                "bookmarks bar must differ between empty hint and populated chips for {:?} ({:?})",
                theme.id,
                pos
            );
            assert!(
                bar_differs(&buf_full, &buf_hov),
                "dirty-rect hover must update bookmarks bar chip for {:?} ({:?})",
                theme.id,
                pos
            );
        }
    }
}

#[test]
fn wave2_renderer_folders_drag_bar_downloads_shimmer_dot_and_security_hover() {
    use crate::config::TabBarPosition;
    use crate::storage::Bookmark;
    use crate::ui::layout::{
        bookmark_chip_logical_width, bookmark_folder_chip_logical_width,
        compute_layout_with_options, LayoutOptions,
    };

    let mut renderer = ChromeRenderer::new();
    let tab_ids = [1u64, 2];
    let ws_ids = [1u64, 2];
    let slots = vec![
        BookmarkBarSlot::Item(Bookmark {
            id: 1,
            url: "https://rust-lang.org/".to_string(),
            title: "Rust".to_string(),
            group_name: "Genel".to_string(),
            created_ms: 1000,
        }),
        BookmarkBarSlot::Folder {
            group_name: "Araştırma".to_string(),
            items: vec![Bookmark {
                id: 2,
                url: "https://docs.rs/".to_string(),
                title: "Docs".to_string(),
                group_name: "Araştırma".to_string(),
                created_ms: 2000,
            }],
        },
    ];
    let widths = vec![
        bookmark_chip_logical_width("Rust"),
        bookmark_folder_chip_logical_width("Araştırma"),
    ];
    let layout = compute_layout_with_options(
        1024,
        640,
        1.0,
        true,
        false,
        None,
        &tab_ids,
        0,
        &ws_ids,
        LayoutOptions {
            tab_bar_position: TabBarPosition::Left,
            show_bookmarks_bar: true,
            show_downloads_btn: true,
            bookmark_bar_widths_logical: widths,
            ..LayoutOptions::default()
        },
    );

    for theme in all_themes() {
        let mut st = ChromeRenderState::sample(theme, &layout);
        st.bookmark_bar_entries = &slots;
        st.bookmark_drag_source_idx = Some(0);
        st.bookmark_drag_insert_x = Some(layout.bookmark_bar_items[1].1.x - 2);
        st.hovered_target = HitTarget::UrlSecurity;
        st.active_downloads_count = 1;
        st.downloads_indeterminate = true;
        st.downloads_anim_phase = 0.35;
        let buf_shimmer = renderer.render_to_bgra(1024, 640, &st).to_vec();
        assert_eq!(buf_shimmer.len(), 1024 * 640 * 4);

        st.active_downloads_count = 0;
        st.downloads_indeterminate = false;
        st.downloads_completed_dot = true;
        let buf_dot = renderer.render_to_bgra(1024, 640, &st).to_vec();
        assert_ne!(buf_shimmer, buf_dot);
    }
}

#[test]
fn wave3_tab_drag_insertion_line_and_workspace_drop_ring_render_in_both_layouts() {
    use crate::config::TabBarPosition;
    use crate::ui::layout::{compute_layout_with_options, LayoutOptions};

    let mut renderer = ChromeRenderer::new();
    let tab_ids = [1u64, 2, 3];
    let ws_ids = [1u64, 2, 3];
    let theme = theme_by_id(ThemeId::SunsetGlass);

    for pos in [TabBarPosition::Left, TabBarPosition::Top] {
        let layout = compute_layout_with_options(
            1200,
            720,
            1.0,
            true,
            false,
            None,
            &tab_ids,
            0,
            &ws_ids,
            LayoutOptions {
                tab_bar_position: pos,
                show_workspaces: true,
                ..LayoutOptions::default()
            },
        );
        let base_state = ChromeRenderState::sample(theme, &layout);
        let base_buf = renderer.render_to_bgra(1200, 720, &base_state).to_vec();

        let mut drag_slot_state = ChromeRenderState::sample(theme, &layout);
        drag_slot_state.dragging_tab_id = Some(1);
        drag_slot_state.drag_insert_slot = Some(2);
        let slot_buf = renderer.render_to_bgra(1200, 720, &drag_slot_state).to_vec();
        assert_ne!(base_buf, slot_buf, "drag insertion bar must visibly render for {pos:?}");

        let mut drag_ws_state = ChromeRenderState::sample(theme, &layout);
        drag_ws_state.dragging_tab_id = Some(1);
        drag_ws_state.drag_hover_workspace = Some(2);
        let ws_buf = renderer.render_to_bgra(1200, 720, &drag_ws_state).to_vec();
        assert_ne!(base_buf, ws_buf, "workspace drop ring must visibly render for {pos:?}");
        assert_ne!(slot_buf, ws_buf);
    }
}

#[test]
fn drag_insert_pos_handles_scrolled_offscreen_tabs_and_zoom_pill_respects_default_zoom() {
    use crate::config::TabBarPosition;
    use crate::ui::layout::{compute_layout_with_options, LayoutOptions};

    // 1. Scrolled Left Rail: tabs 0..2 and 5..6 are Rect::ZERO (off-screen), tabs 2..5 visible.
    let vclip = Rect::new(4, 40, 180, 200);
    let vtabs = vec![
        (1, Rect::ZERO, Rect::ZERO),
        (2, Rect::ZERO, Rect::ZERO),
        (3, Rect::new(4, 40, 180, 34), Rect::ZERO),
        (4, Rect::new(4, 78, 180, 34), Rect::ZERO),
        (5, Rect::new(4, 116, 180, 34), Rect::ZERO),
        (6, Rect::ZERO, Rect::ZERO),
        (7, Rect::ZERO, Rect::ZERO),
    ];
    // Slot 0/1 (scrolled above clip) -> clamps cleanly to clip.y (40).
    assert_eq!(tabs::resolve_drag_insert_pos(&vtabs, 0, vclip, 2, false), Some(40));
    assert_eq!(tabs::resolve_drag_insert_pos(&vtabs, 1, vclip, 2, false), Some(40));
    // Slot 5 (just after visible tab 4) -> sits directly below tab 4 (116+34+1 = 151).
    assert_eq!(tabs::resolve_drag_insert_pos(&vtabs, 5, vclip, 2, false), Some(151));
    // Slot 6/7 (scrolled past bottom) -> clamps cleanly to clip.bottom() - bar_h (238), NOT 40!
    assert_eq!(tabs::resolve_drag_insert_pos(&vtabs, 6, vclip, 2, false), Some(238));
    assert_eq!(tabs::resolve_drag_insert_pos(&vtabs, 7, vclip, 2, false), Some(238));

    // 2. Scrolled Top Tabs: slot past last visible clamps to clip.right() - bar_w, NOT clip.x.
    let hclip = Rect::new(10, 4, 300, 30);
    let htabs = vec![
        (1, Rect::ZERO, Rect::ZERO),
        (2, Rect::new(10, 4, 116, 30), Rect::ZERO),
        (3, Rect::new(130, 4, 116, 30), Rect::ZERO),
        (4, Rect::ZERO, Rect::ZERO),
        (5, Rect::ZERO, Rect::ZERO),
    ];
    assert_eq!(tabs::resolve_drag_insert_pos(&htabs, 0, hclip, 2, true), Some(10));
    assert_eq!(tabs::resolve_drag_insert_pos(&htabs, 3, hclip, 2, true), Some(247));
    assert_eq!(tabs::resolve_drag_insert_pos(&htabs, 4, hclip, 2, true), Some(308));
    assert_eq!(tabs::resolve_drag_insert_pos(&htabs, 5, hclip, 2, true), Some(308));

    // 3. Zoom pill highlights custom zoom relative to default_zoom_percent (e.g., 100% != 125%).
    let mut renderer = ChromeRenderer::new();
    let theme = theme_by_id(ThemeId::SunsetGlass);
    let layout = compute_layout_with_options(
        1200,
        720,
        1.0,
        false,
        false,
        None,
        &[1, 2],
        0,
        &[1],
        LayoutOptions {
            tab_bar_position: TabBarPosition::Left,
            show_zoom_pill: true,
            ..LayoutOptions::default()
        },
    );
    let mut default_match = ChromeRenderState::sample(theme, &layout);
    default_match.zoom_percent = 100;
    default_match.default_zoom_percent = 100;
    let buf_same = renderer.render_to_bgra(1200, 720, &default_match).to_vec();

    let mut custom_vs_default = ChromeRenderState::sample(theme, &layout);
    custom_vs_default.zoom_percent = 100;
    custom_vs_default.default_zoom_percent = 125;
    let buf_diff = renderer.render_to_bgra(1200, 720, &custom_vs_default).to_vec();
    assert_ne!(
        buf_same, buf_diff,
        "100% zoom must render accented when default_zoom_percent is 125%"
    );
}

#[test]
fn wave3_tab_group_palette_wcag_aa_and_chrome_renders_all_wave3_elements_across_8_themes() {
    use crate::config::TabBarPosition;
    use crate::session::{TabGroup, TabGroupColor};
    use crate::theme::contrast_ratio;
    use crate::ui::layout::{compute_layout_with_options, LayoutOptions, LayoutTabGroup};
    use crate::ui::BookmarkBarSlot;

    // 1. Every TabGroupColor across ALL 8 curated themes (including D1c SwissNewsprint) must meet WCAG AA >= 4.5:1.
    for theme in all_themes() {
        for &color in TabGroupColor::all() {
            let (_dot, pill_bg, _border, label_fg) = tabs::tab_group_palette(color, theme);
            let ratio = contrast_ratio(label_fg, pill_bg);
            assert!(
                ratio >= 4.5,
                "TabGroupColor::{color:?} on theme {} has contrast {ratio:.2} < 4.5",
                theme.name
            );
        }
    }

    // 2. Render Left Rail & Top Tabs with colored tab groups, cross-workspace audio badges,
    //    Reader Mode active pill, Media Hub badge, and bookmark/tab drag-drop highlights across all 8 themes.
    let mut renderer = ChromeRenderer::new();
    let tabs_ids = [1u64, 2, 3, 4];
    let workspaces = [1u64, 2];
    let groups = vec![
        TabGroup {
            id: 10,
            name: "PR #42".to_string(),
            color: TabGroupColor::Blue,
            collapsed: false,
        },
        TabGroup {
            id: 11,
            name: "Docs".to_string(),
            color: TabGroupColor::Amber,
            collapsed: true,
        },
    ];
    let layout_groups = vec![
        LayoutTabGroup {
            id: 10,
            name: "PR #42".to_string(),
            collapsed: false,
            tab_count: 2,
        },
        LayoutTabGroup {
            id: 11,
            name: "Docs".to_string(),
            collapsed: true,
            tab_count: 1,
        },
    ];
    let audio_ws = [2u64];
    let bm_slots = vec![
        BookmarkBarSlot::Item(crate::storage::Bookmark {
            id: 1,
            url: "https://example.com".to_string(),
            title: "Example".to_string(),
            group_name: "Genel".to_string(),
            created_ms: 0,
        }),
        BookmarkBarSlot::Folder {
            group_name: "Geliştirme".to_string(),
            items: vec![crate::storage::Bookmark {
                id: 2,
                url: "https://github.com".to_string(),
                title: "GitHub".to_string(),
                group_name: "Geliştirme".to_string(),
                created_ms: 0,
            }],
        },
    ];
    let mut grouped_tabs = sample_tabs().to_vec();
    while grouped_tabs.len() < 4 {
        let mut extra = grouped_tabs[0].clone();
        extra.id = (grouped_tabs.len() + 1) as u64;
        grouped_tabs.push(extra);
    }
    grouped_tabs[0].group_id = Some(10);
    grouped_tabs[1].group_id = Some(10);
    grouped_tabs[2].group_id = Some(11);
    grouped_tabs[3].group_id = None;

    for pos in [TabBarPosition::Left, TabBarPosition::Top] {
        let layout = compute_layout_with_options(
            1280,
            720,
            1.0,
            true,
            false,
            None,
            &tabs_ids,
            0,
            &workspaces,
            LayoutOptions {
                tab_bar_position: pos,
                show_bookmark_star: true,
                show_reader_btn: true,
                show_media_hub: true,
                show_bookmarks_bar: true,
                bookmark_bar_widths_logical: vec![96, 108],
                tab_groups: layout_groups.clone(),
                tab_group_memberships: vec![(1, 10), (2, 10), (3, 11)],
                ..LayoutOptions::default()
            },
        );

        for theme in all_themes() {
            let mut state = ChromeRenderState::sample(theme, &layout);
            state.tabs = &grouped_tabs;
            state.tab_groups = &groups;
            state.audio_workspace_ids = &audio_ws;
            state.is_reader_mode = true;
            state.media_hub_playing_count = 2;
            state.bookmark_bar_entries = &bm_slots;
            state.bookmark_drag_hover_folder = Some(1);
            let buf_active = renderer.render_to_bgra(1280, 720, &state).to_vec();
            assert_eq!(buf_active.len(), 1280 * 720 * 4);

            // Verify toggling reader mode, audio badge & drag highlight visibly changes pixels.
            state.is_reader_mode = false;
            state.audio_workspace_ids = &[];
            state.bookmark_drag_hover_folder = None;
            state.tab_drag_hover_bookmarks_bar = true;
            state.tab_drag_hover_bookmark_folder = Some(1);
            let buf_alt = renderer.render_to_bgra(1280, 720, &state).to_vec();
            assert_ne!(
                buf_active, buf_alt,
                "Wave 3 visual states should alter rendered chrome on {:?} / {}",
                pos, theme.name
            );
        }
    }
}

#[test]
fn wave3b_drag_detach_ready_banner_wcag_aa_and_visual_feedback_across_8_themes() {
    use crate::config::TabBarPosition;
    use crate::theme::contrast_ratio;
    use crate::ui::layout::{compute_layout_with_options, LayoutOptions};

    // 1. Floating detach pill meets WCAG AA >= 4.5:1 across all 8 curated themes,
    //    and D1c SwissNewsprint includes comic-paper ink outline + hard offset shadow.
    for theme in all_themes() {
        let (pill_bg, pill_fg, pill_border, hard_shadow) = detach_banner_palette(theme);
        let ratio = contrast_ratio(pill_fg, pill_bg);
        assert!(
            ratio >= 4.5,
            "detach banner on theme {} has contrast {ratio:.2} < 4.5",
            theme.name
        );
        if theme.id == ThemeId::SwissNewsprint {
            assert_eq!(pill_border, theme.fg, "D1c detach pill must have ink outline");
            assert_eq!(hard_shadow, Some(theme.fg), "D1c detach pill must have hard offset shadow");
        } else {
            assert_eq!(hard_shadow, None);
        }
    }

    // 2. Rendering with drag_detach_ready=true visibly alters chrome (dashed tab + floating pill,
    //    insertion bar hidden) for both Left and Top tab bars across all 8 themes.
    let mut renderer = ChromeRenderer::new();
    let tab_ids = [1u64, 2, 3];
    let ws_ids = [1u64, 2, 3];

    for pos in [TabBarPosition::Left, TabBarPosition::Top] {
        let layout = compute_layout_with_options(
            1280,
            720,
            1.0,
            true,
            false,
            None,
            &tab_ids,
            0,
            &ws_ids,
            LayoutOptions {
                tab_bar_position: pos,
                ..LayoutOptions::default()
            },
        );
        for theme in all_themes() {
            let mut normal_drag = ChromeRenderState::sample(theme, &layout);
            normal_drag.dragging_tab_id = Some(1);
            normal_drag.drag_insert_slot = Some(2);
            normal_drag.drag_detach_ready = false;
            let buf_normal = renderer.render_to_bgra(1280, 720, &normal_drag).to_vec();

            let mut detach_drag = ChromeRenderState::sample(theme, &layout);
            detach_drag.dragging_tab_id = Some(1);
            detach_drag.drag_insert_slot = Some(2); // must be suppressed when drag_detach_ready=true
            detach_drag.drag_detach_ready = true;
            let buf_detach = renderer.render_to_bgra(1280, 720, &detach_drag).to_vec();

            assert_eq!(buf_detach.len(), 1280 * 720 * 4);
            assert_ne!(
                buf_normal, buf_detach,
                "drag_detach_ready=true must visibly render detach banner & dashed tab on {:?} / {}",
                pos, theme.name
            );
        }
    }
}

#[test]
fn v0101_drag_merge_ready_and_external_drop_target_banners_wcag_aa_across_8_themes() {
    use crate::config::TabBarPosition;
    use crate::theme::contrast_ratio;
    use crate::ui::layout::{compute_layout_with_options, LayoutOptions};

    // 1. All 8 themes keep WCAG AA >= 4.5:1 on the transfer banner palette,
    //    with D1c comic-paper ink outline & hard offset shadow intact.
    for theme in all_themes() {
        let (pill_bg, pill_fg, pill_border, hard_shadow) = detach_banner_palette(theme);
        let ratio = contrast_ratio(pill_fg, pill_bg);
        assert!(
            ratio >= 4.5,
            "merge/drop banner on theme {} has contrast {ratio:.2} < 4.5",
            theme.name
        );
        if theme.id == ThemeId::SwissNewsprint {
            assert_eq!(pill_border, theme.fg);
            assert_eq!(hard_shadow, Some(theme.fg));
        }
    }

    // 2. Both `drag_merge_ready` (source window) and `external_tab_drop_target` (target window)
    //    visibly render distinct feedback across Left & Top tab bars on all 8 themes.
    let mut renderer = ChromeRenderer::new();
    let tab_ids = [1u64, 2, 3];
    let ws_ids = [1u64, 2, 3];

    for pos in [TabBarPosition::Left, TabBarPosition::Top] {
        let layout = compute_layout_with_options(
            1280,
            720,
            1.0,
            true,
            false,
            None,
            &tab_ids,
            0,
            &ws_ids,
            LayoutOptions {
                tab_bar_position: pos,
                ..LayoutOptions::default()
            },
        );
        for theme in all_themes() {
            let mut base = ChromeRenderState::sample(theme, &layout);
            base.dragging_tab_id = Some(1);
            base.drag_insert_slot = Some(2);
            let buf_base = renderer.render_to_bgra(1280, 720, &base).to_vec();

            let mut merge_src = ChromeRenderState::sample(theme, &layout);
            merge_src.dragging_tab_id = Some(1);
            merge_src.drag_insert_slot = Some(2);
            merge_src.drag_merge_ready = true;
            let buf_merge_src = renderer.render_to_bgra(1280, 720, &merge_src).to_vec();
            assert_ne!(
                buf_base, buf_merge_src,
                "drag_merge_ready=true must visibly alter chrome on {:?} / {}",
                pos, theme.name
            );

            let idle = ChromeRenderState::sample(theme, &layout);
            let buf_idle = renderer.render_to_bgra(1280, 720, &idle).to_vec();

            let mut drop_tgt = ChromeRenderState::sample(theme, &layout);
            drop_tgt.external_tab_drop_target = true;
            let buf_drop_tgt = renderer.render_to_bgra(1280, 720, &drop_tgt).to_vec();
            assert_ne!(
                buf_idle, buf_drop_tgt,
                "external_tab_drop_target=true must visibly render target banner & drop border on {:?} / {}",
                pos, theme.name
            );
        }
    }
}

#[test]
fn v0102_tiny_tab_list_clip_overflow_never_panics_in_clamp() {
    use crate::config::TabBarPosition;
    use crate::ui::{compute_layout_with_options, LayoutOptions};

    let mut renderer = ChromeRenderer::new();
    let theme = theme_by_id(ThemeId::SwissNocturne);
    for pos in [TabBarPosition::Left, TabBarPosition::Top] {
        let opts = LayoutOptions {
            tab_bar_position: pos,
            ..LayoutOptions::default()
        };
        let mut layout = compute_layout_with_options(
            320,
            240,
            1.0,
            false,
            false,
            None,
            &[1, 2, 3],
            0,
            &[1, 2, 3],
            opts,
        );
        // Reproduce exact crash geometry from last_crash.log: min=24.0 > max=14.0
        layout.max_tab_scroll = 120;
        layout.tab_list_clip = match pos {
            TabBarPosition::Top => Rect::new(layout.top_tab_strip.x, layout.top_tab_strip.y, 14, 24),
            TabBarPosition::Left => Rect::new(layout.left_rail.x, layout.left_rail.y, 32, 14),
        };
        let mut state = ChromeRenderState::sample(theme, &layout);
        state.tab_scroll_offset = 40;
        let buf = renderer.render_to_bgra(320, 240, &state);
        assert_eq!(buf.len(), 320 * 240 * 4);
    }
}
