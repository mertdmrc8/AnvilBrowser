

use crate::config::HOME_PAGE_URL;
use crate::session::{TabGroupColor, TabLifecycleState};
use crate::theme::{Color, ThemeId, ThemeTokens};
use crate::ui::icons::{IconCache, IconId};
use crate::ui::layout::{
    scale_px, ChromeLayout, HitTarget, Rect, MUTE_BTN_SIZE_LOGICAL, NEW_TAB_HEIGHT_LOGICAL,
    TAB_ROW_HEIGHT_LOGICAL, TOP_TAB_HEIGHT_LOGICAL, TOP_TAB_PINNED_WIDTH_LOGICAL,
};


use super::*;

/// Maps a [`TabGroupColor`] to WCAG AA (`>= 4.5:1` label contrast) `(dot_accent, pill_bg, pill_border, label_fg)`
/// harmonized for both dark and light themes (including `D1c` Swiss Warm Newsprint ink outline).
pub fn tab_group_palette(
    color: TabGroupColor,
    theme: &ThemeTokens,
) -> (Color, Color, Color, Color) {
    let fallback = if theme.is_dark {
        Color::hex(0x000000)
    } else {
        Color::hex(0xFFFFFF)
    };
    let base_bg = theme.bg.opaque_over(fallback);
    if theme.is_dark {
        let (dot, raw_bg, raw_border, fg) = match color {
            TabGroupColor::Blue => (
                Color::hex(0x60A5FA),
                Color::rgba(0x3B, 0x82, 0xF6, 0x33),
                Color::rgba(0x60, 0xA5, 0xFA, 0xA0),
                Color::hex(0xEFF6FF),
            ),
            TabGroupColor::Emerald => (
                Color::hex(0x34D399),
                Color::rgba(0x10, 0xB9, 0x81, 0x30),
                Color::rgba(0x34, 0xD3, 0x99, 0xA0),
                Color::hex(0xECFDF5),
            ),
            TabGroupColor::Amber => (
                Color::hex(0xFBBF24),
                Color::rgba(0xF5, 0x9E, 0x0B, 0x30),
                Color::rgba(0xFB, 0xBF, 0x24, 0xA0),
                Color::hex(0xFFFBEB),
            ),
            TabGroupColor::Rose => (
                Color::hex(0xFB7185),
                Color::rgba(0xF4, 0x3F, 0x5E, 0x30),
                Color::rgba(0xFB, 0x71, 0x85, 0xA0),
                Color::hex(0xFFF1F2),
            ),
            TabGroupColor::Violet => (
                Color::hex(0xA78BFA),
                Color::rgba(0x8B, 0x5C, 0xF6, 0x33),
                Color::rgba(0xA7, 0x8B, 0xFA, 0xA0),
                Color::hex(0xF5F3FF),
            ),
            TabGroupColor::Cyan => (
                Color::hex(0x22D3EE),
                Color::rgba(0x06, 0xB6, 0xD4, 0x30),
                Color::rgba(0x22, 0xD3, 0xEE, 0xA0),
                Color::hex(0xECFEFF),
            ),
        };
        let bg = raw_bg.opaque_over(base_bg);
        let border = raw_border.opaque_over(bg);
        (dot, bg, border, fg)
    } else {
        let (dot, raw_bg, raw_border, fg) = match color {
            TabGroupColor::Blue => (
                Color::hex(0x1D4ED8),
                Color::rgba(0x25, 0x63, 0xEB, 0x1A),
                Color::rgba(0x1D, 0x4E, 0xD8, 0x99),
                Color::hex(0x1E3A8A),
            ),
            TabGroupColor::Emerald => (
                Color::hex(0x047857),
                Color::rgba(0x05, 0x96, 0x69, 0x1A),
                Color::rgba(0x04, 0x78, 0x57, 0x99),
                Color::hex(0x064E3B),
            ),
            TabGroupColor::Amber => (
                Color::hex(0xB45309),
                Color::rgba(0xD9, 0x77, 0x06, 0x1C),
                Color::rgba(0xB4, 0x53, 0x09, 0x99),
                Color::hex(0x78350F),
            ),
            TabGroupColor::Rose => (
                Color::hex(0xBE123C),
                Color::rgba(0xE1, 0x1D, 0x48, 0x1A),
                Color::rgba(0xBE, 0x12, 0x3C, 0x99),
                Color::hex(0x881337),
            ),
            TabGroupColor::Violet => (
                Color::hex(0x6D28D9),
                Color::rgba(0x7C, 0x3A, 0xED, 0x1A),
                Color::rgba(0x6D, 0x28, 0xD9, 0x99),
                Color::hex(0x4C1D95),
            ),
            TabGroupColor::Cyan => (
                Color::hex(0x0E7490),
                Color::rgba(0x08, 0x91, 0xB2, 0x1A),
                Color::rgba(0x0E, 0x74, 0x90, 0x99),
                Color::hex(0x164E63),
            ),
        };
        let bg = raw_bg.opaque_over(base_bg);
        let border = if theme.id == ThemeId::SwissNewsprint {
            theme.fg
        } else {
            raw_border.opaque_over(bg)
        };
        (dot, bg, border, fg)
    }
}

pub(super) fn is_split_active(layout: &ChromeLayout) -> bool {
    layout.secondary_webview.is_some_and(|r| !r.is_empty())
}

/// Resolves the clamped pixel coordinate (`x` for top tabs, `y` for left rail) of the tab drag
/// insertion bar for `slot`, safely handling off-screen (`Rect::ZERO`) scrolled tabs by falling
/// back to the adjacent visible tab or clamping to the appropriate start/end edge of `clip`.
pub(super) fn resolve_drag_insert_pos(
    tab_rects: &[(crate::session::TabId, Rect, Rect)],
    slot: usize,
    clip: Rect,
    bar_thickness: i32,
    is_horizontal: bool,
) -> Option<i32> {
    if tab_rects.is_empty() || clip.is_empty() {
        return None;
    }
    let start = |r: Rect| if is_horizontal { r.x } else { r.y };
    let end = |r: Rect| if is_horizontal { r.right() } else { r.bottom() };
    let clip_start = start(clip);
    let clip_end = end(clip);
    let max_pos = (clip_end - bar_thickness).max(clip_start);

    let raw = if let Some((_, r, _)) = tab_rects.get(slot).filter(|(_, r, _)| !r.is_empty()) {
        start(*r) - bar_thickness / 2 - 1
    } else if slot > 0 {
        if let Some((_, prev_r, _)) = tab_rects
            .get(slot - 1)
            .filter(|(_, r, _)| !r.is_empty())
        {
            end(*prev_r) + 1
        } else {
            let first_vis = tab_rects.iter().position(|(_, r, _)| !r.is_empty())?;
            let last_vis = tab_rects.iter().rposition(|(_, r, _)| !r.is_empty())?;
            if slot <= first_vis {
                clip_start
            } else if slot > last_vis {
                max_pos
            } else if let Some((_, r, _)) = tab_rects[..slot]
                .iter()
                .rev()
                .find(|(_, r, _)| !r.is_empty())
            {
                end(*r) + 1
            } else {
                start(tab_rects[first_vis].1) - bar_thickness / 2 - 1
            }
        }
    } else {
        let first_vis = tab_rects.iter().position(|(_, r, _)| !r.is_empty())?;
        if slot <= first_vis {
            clip_start
        } else {
            start(tab_rects[first_vis].1) - bar_thickness / 2 - 1
        }
    };
    Some(raw.clamp(clip_start, max_pos))
}


pub(super) fn draw_top_tab_strip(
    pm: &mut tiny_skia::PixmapMut<'_>,
    state: &ChromeRenderState<'_>,
    pal: &ChromePalette,
    dpi: f32,
    icons: &mut IconCache,
    text: &mut TextPainter,
) {
    let layout = state.layout;
    let theme = state.theme;
    let strip = layout.top_tab_strip;
    let ctrl_r = theme.ctrl_radius * dpi;

    if pal.is_glass {
        fill_rect_linear_v(pm, strip, pal.bar_bg_top, pal.bar_bg_bot);
        let glow_r = (strip.w as f32 * 0.40).max(160.0);
        fill_radial_glow_mode(
            pm,
            strip,
            strip.x as f32 + strip.w as f32 * 0.14,
            strip.y as f32 - 2.0,
            glow_r,
            scale_alpha(pal.ambient_glow, 0.58),
            pal.use_transparent_glass,
        );
        fill_radial_glow_mode(
            pm,
            strip,
            strip.x as f32 + strip.w as f32 * 0.52,
            strip.y as f32 - 6.0,
            glow_r * 0.80,
            scale_alpha(pal.secondary_glow, 0.42),
            pal.use_transparent_glass,
        );
        draw_hline_clipped(
            pm,
            strip.x,
            strip.right(),
            strip.y,
            scale_alpha(pal.specular_top, 0.58),
            strip,
        );
    } else {
        fill_rect(pm, strip, pal.base_bg);
    }
    let sep = Rect::new(strip.x, strip.bottom() - 1, strip.w, 1);
    fill_rect(pm, sep, pal.border_eff);

    let split_active = is_split_active(layout);
    let hover_a = state.motion.hover_alpha.clamp(0.0, 1.0);
    let tab_pulse = state.motion.tab_switch_pulse.clamp(0.0, 1.0);
    let gliding_indicator_x = state.motion.active_tab_indicator_pos;
    let clip = layout.tab_list_clip;
    if !clip.is_empty() {
        let fav_sz = tab_favicon_slot_px(dpi);
        let icon_sz = fav_sz;
        let close_icon_sz = scale_px(11, dpi).max(1) as u32;
        let mute_icon_sz = scale_px(11, dpi).max(1) as u32;
        let full_tab_h = scale_px(TOP_TAB_HEIGHT_LOGICAL, dpi).max(1);
        let full_close_sz = scale_px(16, dpi).max(1);
        let full_mute_sz = scale_px(MUTE_BTN_SIZE_LOGICAL, dpi).max(12);
        let full_compact_mute_sz = scale_px(13, dpi).max(10);
        let full_tab_w = scale_px(116, dpi).max(1);
        let pinned_tab_w = scale_px(TOP_TAB_PINNED_WIDTH_LOGICAL, dpi).max(1);

        let mut inferred_tab_w = full_tab_w;
        for &(tid, tr, _) in &layout.tab_rects {
            let is_pin = state.tabs.iter().find(|t| t.id == tid).is_some_and(|t| t.pinned);
            if !is_pin && tr.w > inferred_tab_w {
                inferred_tab_w = tr.w;
            }
        }

        let mut primary_indicator_meta: Option<(i32, i32)> = None;

        // Render colored Tab Group header pills in Top Tab Strip.
        for &(group_id, raw_gr) in &layout.tab_group_rects {
            let gr = intersect_rect(raw_gr, clip);
            if gr.is_empty() {
                continue;
            }
            let Some(group) = state.tab_groups.iter().find(|g| g.id == group_id) else {
                continue;
            };
            let (dot_col, pill_bg, pill_border, label_fg) = tab_group_palette(group.color, theme);
            let hovered = state.hovered_target == HitTarget::TabGroupHeader(group_id);
            let bg = if hovered {
                mix_color(pill_bg, pal.hover_eff, 0.35 * hover_a)
            } else {
                pill_bg
            };
            let stroke_w = if theme.id == ThemeId::SwissNewsprint {
                (1.3 * dpi).max(1.2)
            } else {
                1.0
            };
            let pill_r = if pal.is_swiss && theme.id != ThemeId::SwissNewsprint {
                2.0 * dpi
            } else {
                (theme.ctrl_radius * dpi).min(gr.h as f32 * 0.45)
            };
            draw_rounded_rect_clipped(pm, gr, pill_r, Some(bg), Some((pill_border, stroke_w)), clip);
            let dot_sz = scale_px(7, dpi).max(5);
            let dx = gr.x + scale_px(6, dpi);
            let dy = gr.y + (gr.h - dot_sz) / 2;
            draw_rounded_rect_clipped(
                pm,
                Rect::new(dx, dy, dot_sz, dot_sz),
                dot_sz as f32 * 0.5,
                Some(dot_col),
                None,
                clip,
            );
            let member_count = state
                .tabs
                .iter()
                .filter(|t| t.group_id == Some(group_id) && !t.pinned)
                .count();
            let lbl = if group.collapsed {
                format!("{} ({})", group.name, member_count)
            } else {
                group.name.clone()
            };
            let chev_sz = scale_px(9, dpi).max(8) as u32;
            let chev_x = (gr.right() - scale_px(4, dpi) - chev_sz as i32).max(dx + dot_sz);
            let tx = dx + dot_sz + scale_px(4, dpi);
            let tw = (chev_x - scale_px(2, dpi) - tx).max(0);
            if tw > 0 {
                text.draw_line(
                    pm,
                    &lbl,
                    Rect::new(tx, gr.y, tw, gr.h),
                    10.2 * dpi,
                    label_fg,
                    false,
                    true,
                    TextAlign::Left,
                    clip,
                );
            }
            if chev_x + chev_sz as i32 <= gr.right() {
                let cy = gr.y + (gr.h - chev_sz as i32) / 2;
                if group.collapsed {
                    text.draw_line(
                        pm,
                        "›",
                        Rect::new(chev_x, gr.y, chev_sz as i32, gr.h),
                        10.5 * dpi,
                        label_fg,
                        false,
                        true,
                        TextAlign::Center,
                        clip,
                    );
                } else {
                    draw_icon(
                        pm,
                        icons,
                        IconId::ChevronDown,
                        chev_sz,
                        label_fg,
                        chev_x,
                        cy,
                        clip,
                        0.85,
                    );
                }
            }
        }

        for &(tab_id, raw_tab_rect, raw_close_rect) in &layout.tab_rects {
            let tab_rect = intersect_rect(raw_tab_rect, clip);
            if tab_rect.is_empty() {
                continue;
            }
            let tab = state.tabs.iter().find(|t| t.id == tab_id);
            let show_pinned = tab.is_some_and(|t| t.pinned);
            let expected_w = if show_pinned { pinned_tab_w } else { inferred_tab_w };
            let unclipped_tab = unclipped_col_rect(tab_rect, clip, expected_w, full_tab_h);
            let close_rect = intersect_rect(raw_close_rect, tab_rect);
            let lifecycle = tab.map_or(TabLifecycleState::BackgroundLive, |t| t.lifecycle);
            let is_sleeping = lifecycle == TabLifecycleState::Sleeping;
            let is_primary_active = tab_id == state.active_tab_id;
            let is_visible_in_split = split_active && lifecycle == TabLifecycleState::Active;
            let is_active = is_primary_active || is_visible_in_split;
            let is_close_hovered = state.hovered_target == HitTarget::TabClose(tab_id);
            let is_mute_hovered = state.hovered_target == HitTarget::TabMute(tab_id);
            let is_hovered = state.hovered_target == HitTarget::Tab(tab_id)
                || is_close_hovered
                || is_mute_hovered;
            let is_dragged = state.dragging_tab_id == Some(tab_id);

            if is_active {
                let border = if is_primary_active {
                    if pal.is_swiss {
                        pal.border_eff
                    } else {
                        pal.accent_border_eff
                    }
                } else {
                    pal.border_eff
                };
                let active_base = if pal.is_glass {
                    pal.tab_active_eff
                } else {
                    pal.surface_eff
                };
                let (fill_top, fill_bot) = pill_sheen(active_base, pal, 0.09);
                if pal.is_swiss {
                    let active_border = if is_primary_active && tab_pulse > 0.005 {
                        mix_color_alpha(border, theme.accent, tab_pulse * 0.85)
                    } else {
                        border
                    };
                    draw_rounded_rect_clipped(
                        pm,
                        unclipped_tab,
                        ctrl_r,
                        Some(active_base),
                        Some((active_border, 1.0)),
                        clip,
                    );
                    if is_primary_active && tab_pulse > 0.005 {
                        draw_rounded_rect_clipped(
                            pm,
                            unclipped_tab,
                            ctrl_r,
                            Some(scale_alpha(pal.accent, 0.11 * tab_pulse)),
                            None,
                            clip,
                        );
                    }
                } else {
                    draw_glass_pill_clipped(
                        pm,
                        unclipped_tab,
                        ctrl_r,
                        fill_top,
                        fill_bot,
                        pal.specular_top,
                        border,
                        1.0,
                        clip,
                    );
                    if is_primary_active && tab_pulse > 0.005 {
                        draw_rounded_rect_clipped(
                            pm,
                            unclipped_tab,
                            ctrl_r,
                            Some(scale_alpha(pal.accent, 0.16 * tab_pulse)),
                            Some((scale_alpha(theme.accent, 0.35 * tab_pulse), 1.0)),
                            clip,
                        );
                    }
                }
                let bar_h = scale_px(if pal.is_swiss { 3 } else { 2 }, dpi).max(2);
                let inset = if pal.is_swiss {
                    0
                } else {
                    scale_px(8, dpi).min(unclipped_tab.w / 4)
                };
                let bar_w = (unclipped_tab.w - 2 * inset).max(0);
                if is_primary_active && gliding_indicator_x.is_some() {
                    primary_indicator_meta = Some((
                        if pal.is_swiss {
                            unclipped_tab.y
                        } else {
                            unclipped_tab.y + 1
                        },
                        bar_w,
                    ));
                } else if bar_w > 0 {
                    let accent_bar = Rect::new(
                        unclipped_tab.x + inset,
                        if pal.is_swiss {
                            unclipped_tab.y
                        } else {
                            unclipped_tab.y + 1
                        },
                        bar_w,
                        bar_h,
                    );
                    if pal.is_glass && is_primary_active {
                        let glow_bar = Rect::new(
                            accent_bar.x - 1,
                            accent_bar.y,
                            accent_bar.w + 2,
                            accent_bar.h + scale_px(2, dpi).max(2),
                        );
                        draw_rounded_rect_clipped(
                            pm,
                            glow_bar,
                            glow_bar.h as f32 * 0.5,
                            Some(scale_alpha(pal.accent, 0.28 + 0.32 * tab_pulse)),
                            None,
                            clip,
                        );
                    }
                    let ind_r = if pal.is_swiss { 0.0 } else { bar_h as f32 * 0.5 };
                    let ind_color = if is_primary_active {
                        theme.accent
                    } else {
                        scale_alpha(theme.accent, 0.45)
                    };
                    draw_rounded_rect_clipped(
                        pm,
                        accent_bar,
                        ind_r,
                        Some(ind_color),
                        None,
                        clip,
                    );
                }
            } else if is_hovered {
                let (fill_top, fill_bot) = pill_sheen(pal.hover_eff, pal, 0.06);
                let spec = scale_alpha(pal.specular_top, 0.72 * hover_a);
                if pal.is_glass {
                    draw_glass_pill_clipped(
                        pm,
                        unclipped_tab,
                        ctrl_r,
                        scale_alpha(fill_top, hover_a),
                        scale_alpha(fill_bot, hover_a),
                        spec,
                        scale_alpha(pal.border_eff, hover_a),
                        1.0,
                        clip,
                    );
                } else {
                    draw_rounded_rect_clipped(
                        pm,
                        unclipped_tab,
                        ctrl_r,
                        Some(scale_alpha(pal.hover_eff, hover_a)),
                        None,
                        clip,
                    );
                }
            }
            if is_dragged {
                if state.drag_detach_ready || state.drag_merge_ready {
                    let halo = Rect::new(
                        unclipped_tab.x - 1,
                        unclipped_tab.y - 1,
                        unclipped_tab.w + 2,
                        unclipped_tab.h + 2,
                    );
                    draw_rounded_rect_clipped(
                        pm,
                        halo,
                        ctrl_r + 1.0,
                        None,
                        Some((scale_alpha(theme.accent, 0.45), (2.2 * dpi).max(2.0))),
                        clip,
                    );
                    draw_dashed_rounded_rect_clipped(
                        pm,
                        unclipped_tab,
                        ctrl_r,
                        Some(scale_alpha(theme.accent, 0.22)),
                        (theme.accent, (1.8 * dpi).max(1.5), 4.0 * dpi, 3.0 * dpi),
                        clip,
                    );
                } else {
                    let halo = Rect::new(
                        unclipped_tab.x - 1,
                        unclipped_tab.y - 1,
                        unclipped_tab.w + 2,
                        unclipped_tab.h + 2,
                    );
                    draw_rounded_rect_clipped(
                        pm,
                        halo,
                        ctrl_r + 1.0,
                        None,
                        Some((scale_alpha(theme.accent, 0.34), (2.0 * dpi).max(2.0))),
                        clip,
                    );
                    draw_rounded_rect_clipped(
                        pm,
                        unclipped_tab,
                        ctrl_r,
                        Some(scale_alpha(theme.accent, 0.14)),
                        Some((theme.accent, (1.5 * dpi).max(1.5))),
                        clip,
                    );
                }
            }

            // Colored bottom accent line for tabs belonging to a TabGroup in Top Tabs.
            if let Some(grp_col) = tab
                .and_then(|t| t.group_id)
                .and_then(|gid| state.tab_groups.iter().find(|g| g.id == gid))
                .map(|g| tab_group_palette(g.color, theme).0)
            {
                let g_h = scale_px(2, dpi).max(2);
                let g_inset = scale_px(6, dpi).min(unclipped_tab.w / 4);
                let g_w = (unclipped_tab.w - 2 * g_inset).max(2);
                let g_bar = Rect::new(
                    unclipped_tab.x + g_inset,
                    unclipped_tab.bottom() - g_h,
                    g_w,
                    g_h,
                );
                draw_rounded_rect_clipped(pm, g_bar, g_h as f32 * 0.5, Some(grp_col), None, clip);
            }

            let is_home_tab = tab.is_some_and(|t| t.url.eq_ignore_ascii_case(HOME_PAGE_URL));
            let favicon = if is_home_tab {
                None
            } else {
                state.tab_favicons.get(&tab_id)
            };
            let fallback_icon = if is_home_tab {
                IconId::Home
            } else if is_sleeping {
                IconId::Sleep
            } else {
                IconId::Globe
            };
            let icon_tint = if is_active {
                theme.fg
            } else {
                theme.muted_fg
            };
            let opacity = if is_sleeping { SLEEP_OPACITY } else { 1.0 };
            let pad_x = scale_px(8, dpi);
            let show_swiss_idx =
                pal.is_swiss && !show_pinned && unclipped_tab.w >= scale_px(76, dpi);
            let ix = if show_pinned {
                unclipped_tab.x + (unclipped_tab.w - icon_sz as i32) / 2
            } else if show_swiss_idx {
                let tab_num = state
                    .tabs
                    .iter()
                    .position(|t| t.id == tab_id)
                    .unwrap_or(0)
                    + 1;
                let idx_label = format!("{tab_num:02}");
                let idx_w = scale_px(if tab_num >= 100 { 22 } else { 16 }, dpi);
                let idx_rect = Rect::new(unclipped_tab.x + pad_x, unclipped_tab.y, idx_w, unclipped_tab.h);
                let idx_fg = if is_primary_active {
                    theme.accent
                } else {
                    theme.muted_fg
                };
                text.draw_line(
                    pm,
                    &idx_label,
                    idx_rect,
                    9.5 * dpi,
                    idx_fg,
                    true,
                    is_primary_active,
                    TextAlign::Left,
                    clip,
                );
                idx_rect.right() + scale_px(3, dpi)
            } else {
                unclipped_tab.x + pad_x
            };
            let iy = unclipped_tab.y + (unclipped_tab.h - icon_sz as i32) / 2;
            if let Some(fav_pm) = favicon {
                blit_favicon_clipped(pm, fav_pm, ix, iy, icon_sz, clip, opacity);
            } else {
                draw_icon(pm, icons, fallback_icon, icon_sz, icon_tint, ix, iy, clip, opacity);
            }

            let mute_rect = layout
                .tab_mute_rects
                .iter()
                .find(|&&(id, _)| id == tab_id)
                .map_or(Rect::ZERO, |&(_, r)| intersect_rect(r, tab_rect));
            let show_mute = !mute_rect.is_empty()
                && tab.is_some_and(|t| t.muted || t.playing_audio);

            let row_bg = if is_active {
                pal.surface_eff
            } else if is_hovered {
                pal.hover_eff
            } else {
                pal.base_bg
            };

            // Pin indicator (separate from audio so audio never overwrites pin).
            if show_pinned {
                let pin_icon_sz = scale_px(9, dpi).max(8) as u32;
                let badge_sz = pin_icon_sz as i32 + scale_px(2, dpi);
                let bx = unclipped_tab.right() - badge_sz - scale_px(2, dpi);
                let by = unclipped_tab.bottom() - badge_sz - scale_px(2, dpi);
                let badge_r = Rect::new(bx, by, badge_sz, badge_sz);
                draw_rounded_rect_clipped(
                    pm,
                    badge_r,
                    badge_sz as f32 * 0.5,
                    Some(row_bg),
                    None,
                    clip,
                );
                let px = bx + (badge_sz - pin_icon_sz as i32) / 2;
                let py = by + (badge_sz - pin_icon_sz as i32) / 2;
                draw_icon(pm, icons, IconId::Pin, pin_icon_sz, theme.accent, px, py, clip, 1.0);
            } else if is_sleeping && favicon.is_some() {
                let sleep_icon_sz = scale_px(9, dpi).max(8) as u32;
                let badge_sz = sleep_icon_sz as i32 + scale_px(2, dpi);
                let bx = ix + icon_sz as i32 - badge_sz + scale_px(3, dpi);
                let by = iy + icon_sz as i32 - badge_sz + scale_px(3, dpi);
                let badge_r = Rect::new(bx, by, badge_sz, badge_sz);
                draw_rounded_rect_clipped(
                    pm,
                    badge_r,
                    badge_sz as f32 * 0.5,
                    Some(row_bg),
                    None,
                    clip,
                );
                let sx = bx + (badge_sz - sleep_icon_sz as i32) / 2;
                let sy = by + (badge_sz - sleep_icon_sz as i32) / 2;
                draw_icon(
                    pm,
                    icons,
                    IconId::Sleep,
                    sleep_icon_sz,
                    theme.muted_fg,
                    sx,
                    sy,
                    clip,
                    1.0,
                );
            }

            let show_audio = tab.is_some_and(|t| t.playing_audio);
            if show_audio && !show_mute && !show_pinned {
                let dot_sz = scale_px(6, dpi).max(4);
                let ring_pad = scale_px(1, dpi).max(1);
                let outer_sz = dot_sz + ring_pad * 2;
                let dot_x = ix + icon_sz as i32 - dot_sz + scale_px(2, dpi);
                let dot_y = iy + icon_sz as i32 - dot_sz + scale_px(2, dpi);
                let ring_rect =
                    Rect::new(dot_x - ring_pad, dot_y - ring_pad, outer_sz, outer_sz);
                draw_rounded_rect_clipped(
                    pm,
                    ring_rect,
                    outer_sz as f32 * 0.5,
                    Some(row_bg),
                    None,
                    clip,
                );
                let dot_rect = Rect::new(dot_x, dot_y, dot_sz, dot_sz);
                draw_rounded_rect_clipped(
                    pm,
                    dot_rect,
                    dot_sz as f32 * 0.5,
                    Some(theme.accent),
                    None,
                    clip,
                );
            }

            let show_close = !show_pinned
                && !close_rect.is_empty()
                && (is_primary_active || is_hovered || is_close_hovered || is_mute_hovered);
            let unclipped_close = Rect::new(
                unclipped_tab.right() - scale_px(6, dpi) - full_close_sz,
                unclipped_tab.y + (unclipped_tab.h - full_close_sz) / 2,
                full_close_sz,
                full_close_sz,
            );
            let unclipped_mute = if show_pinned {
                Rect::new(
                    unclipped_tab.right() - full_compact_mute_sz,
                    unclipped_tab.y,
                    full_compact_mute_sz,
                    full_compact_mute_sz,
                )
            } else {
                let mx = if !close_rect.is_empty() {
                    unclipped_close.x - scale_px(2, dpi) - full_mute_sz
                } else {
                    unclipped_tab.right() - scale_px(6, dpi) - full_mute_sz
                };
                Rect::new(
                    mx,
                    unclipped_tab.y + (unclipped_tab.h - full_mute_sz) / 2,
                    full_mute_sz,
                    full_mute_sz,
                )
            };
            if !show_pinned {
                let title_right = if show_mute {
                    unclipped_mute.x - scale_px(4, dpi)
                } else if show_close {
                    unclipped_close.x - scale_px(4, dpi)
                } else {
                    unclipped_tab.right() - scale_px(8, dpi)
                };
                let title_x = ix + icon_sz as i32 + scale_px(6, dpi);
                let title_w = (title_right - title_x).max(0);
                if title_w > 0 {
                    let title = tab.map_or("", |t| t.title.as_str());
                    let text_color = if is_sleeping {
                        theme.muted_fg
                    } else if is_active {
                        theme.fg
                    } else {
                        theme.muted_fg
                    };
                    let title_rect = Rect::new(title_x, unclipped_tab.y, title_w, unclipped_tab.h);
                    text.draw_line(
                        pm,
                        title,
                        title_rect,
                        11.5 * dpi,
                        text_color,
                        false,
                        is_primary_active,
                        TextAlign::Left,
                        clip,
                    );
                }
            }

            if show_mute {
                let is_muted = tab.is_some_and(|t| t.muted);
                if show_pinned {
                    let badge_bg = if is_mute_hovered {
                        pal.hover_eff
                    } else if is_active {
                        pal.tab_active_eff
                    } else {
                        pal.surface_eff
                    };
                    draw_rounded_rect_clipped(
                        pm,
                        unclipped_mute,
                        unclipped_mute.h as f32 * 0.5,
                        Some(badge_bg),
                        Some((pal.border_eff, 1.0)),
                        clip,
                    );
                } else if is_mute_hovered {
                    draw_rounded_rect_clipped(
                        pm,
                        unclipped_mute,
                        unclipped_mute.h as f32 * 0.5,
                        Some(scale_alpha(pal.hover_eff, hover_a)),
                        None,
                        clip,
                    );
                }
                let mute_tint = if is_muted {
                    theme.danger_fg()
                } else {
                    theme.accent
                };
                let mx = unclipped_mute.x + (unclipped_mute.w - mute_icon_sz as i32) / 2;
                let my = unclipped_mute.y + (unclipped_mute.h - mute_icon_sz as i32) / 2;
                draw_icon(
                    pm,
                    icons,
                    if is_muted { IconId::Mute } else { IconId::Audio },
                    mute_icon_sz,
                    mute_tint,
                    mx,
                    my,
                    clip,
                    1.0,
                );
            }

            if show_close {
                if is_close_hovered {
                    draw_rounded_rect_clipped(
                        pm,
                        unclipped_close,
                        4.0 * dpi,
                        Some(scale_alpha(pal.hover_eff, hover_a)),
                        None,
                        clip,
                    );
                }
                let cx = unclipped_close.x + (unclipped_close.w - close_icon_sz as i32) / 2;
                let cy = unclipped_close.y + (unclipped_close.h - close_icon_sz as i32) / 2;
                let close_tint = if is_close_hovered {
                    mix_color(theme.muted_fg, theme.fg, hover_a)
                } else {
                    theme.muted_fg
                };
                draw_icon(
                    pm,
                    icons,
                    IconId::Close,
                    close_icon_sz,
                    close_tint,
                    cx,
                    cy,
                    clip,
                    1.0,
                );
            }
        }

        if let (Some(ind_cx), Some((bar_y, bar_w))) =
            (gliding_indicator_x, primary_indicator_meta)
        {
            if bar_w > 0 {
                let bar_h = scale_px(if pal.is_swiss { 3 } else { 2 }, dpi).max(2);
                let bar_x = ind_cx.round() as i32 - bar_w / 2;
                let accent_bar = Rect::new(bar_x, bar_y, bar_w, bar_h);
                if !intersect_rect(accent_bar, clip).is_empty() {
                    if pal.is_glass {
                        let glow_bar = Rect::new(
                            accent_bar.x - 1,
                            accent_bar.y,
                            accent_bar.w + 2,
                            accent_bar.h + scale_px(2, dpi).max(2),
                        );
                        draw_rounded_rect_clipped(
                            pm,
                            glow_bar,
                            glow_bar.h as f32 * 0.5,
                            Some(scale_alpha(pal.accent, 0.28 + 0.32 * tab_pulse)),
                            None,
                            clip,
                        );
                    }
                    let ind_r = if pal.is_swiss { 0.0 } else { bar_h as f32 * 0.5 };
                    draw_rounded_rect_clipped(
                        pm,
                        accent_bar,
                        ind_r,
                        Some(theme.accent),
                        None,
                        clip,
                    );
                }
            }
        }
        // Crisp 2px glowing vertical accent insertion bar during tab drag in Top Tab Strip
        // (hidden when cursor is pulled out into tear-off detach or cross-window merge mode).
        if !state.drag_detach_ready && !state.drag_merge_ready {
            if let Some(slot) = state.drag_insert_slot {
                let bar_w = scale_px(2, dpi).max(2);
                if let Some(ins_x) =
                    resolve_drag_insert_pos(&layout.tab_rects, slot, clip, bar_w, true)
                {
                    let pad_y = scale_px(4, dpi);
                    let ins_h = (clip.h - 2 * pad_y).max(6);
                    let ins_y = clip.y + pad_y;
                    let glow_rect = Rect::new(ins_x - 1, ins_y - 1, bar_w + 2, ins_h + 2);
                    draw_rounded_rect_clipped(
                        pm,
                        glow_rect,
                        (bar_w as f32 + 2.0) * 0.5,
                        Some(scale_alpha(theme.accent, 0.32)),
                        None,
                        clip,
                    );
                    draw_rounded_rect_clipped(
                        pm,
                        Rect::new(ins_x, ins_y, bar_w, ins_h),
                        bar_w as f32 * 0.5,
                        Some(theme.accent),
                        None,
                        clip,
                    );
                }
            }
        }
        // Glowing accent drop-zone border when another AnvilBrowser window drags a tab over us.
        if state.external_tab_drop_target && !clip.is_empty() {
            let inset = scale_px(2, dpi).max(1);
            let zone = Rect::new(
                clip.x + inset,
                clip.y + inset,
                (clip.w - 2 * inset).max(4),
                (clip.h - 2 * inset).max(4),
            );
            let zone_r = (theme.ctrl_radius * dpi).min(zone.h as f32 * 0.35);
            let halo = Rect::new(
                (zone.x - 1).max(clip.x),
                (zone.y - 1).max(clip.y),
                (zone.w + 2).min(clip.w),
                (zone.h + 2).min(clip.h),
            );
            draw_rounded_rect_clipped(
                pm,
                halo,
                zone_r + 1.0,
                Some(scale_alpha(theme.accent, 0.14)),
                Some((scale_alpha(theme.accent, 0.42), (3.0 * dpi).max(2.5))),
                clip,
            );
            let border_col = if theme.id == crate::theme::ThemeId::SwissNewsprint {
                theme.fg
            } else {
                theme.accent
            };
            draw_rounded_rect_clipped(
                pm,
                zone,
                zone_r,
                None,
                Some((border_col, (2.0 * dpi).max(1.8))),
                clip,
            );
        }
        // Horizontal overflow fade masks + thin scroll thumb indicator for Top Tabs.
        if layout.max_tab_scroll > 0 {
            let fade_w = scale_px(22, dpi).min(clip.w / 3);
            let edge_color = if pal.is_glass {
                pal.bar_bg_top
            } else {
                pal.base_bg
            };
            if state.tab_scroll_offset > 0 && fade_w > 0 {
                fill_rect_linear_h_mode(
                    pm,
                    Rect::new(clip.x, clip.y, fade_w, clip.h),
                    edge_color,
                    Color::rgba(edge_color.r, edge_color.g, edge_color.b, 0),
                    pal.use_transparent_glass,
                );
            }
            if state.tab_scroll_offset < layout.max_tab_scroll && fade_w > 0 {
                fill_rect_linear_h_mode(
                    pm,
                    Rect::new(clip.right() - fade_w, clip.y, fade_w, clip.h),
                    Color::rgba(edge_color.r, edge_color.g, edge_color.b, 0),
                    edge_color,
                    pal.use_transparent_glass,
                );
            }
            let thumb_h = scale_px(2, dpi).max(2);
            let total_w = (clip.w + layout.max_tab_scroll).max(1);
            let max_thumb_w = (clip.w as f32).max(1.0);
            let min_thumb_w = (scale_px(24, dpi) as f32).min(max_thumb_w);
            let thumb_w = ((clip.w as f32 / total_w as f32) * clip.w as f32)
                .round()
                .clamp(min_thumb_w, max_thumb_w) as i32;
            let travel = (clip.w - thumb_w).max(0);
            let ratio = state.tab_scroll_offset.clamp(0, layout.max_tab_scroll) as f32
                / layout.max_tab_scroll as f32;
            let thumb_x = clip.x + (ratio * travel as f32).round() as i32;
            let thumb_y = (clip.bottom() - thumb_h - 1).max(clip.y);
            draw_rounded_rect_clipped(
                pm,
                Rect::new(thumb_x, thumb_y, thumb_w, thumb_h),
                thumb_h as f32 * 0.5,
                Some(scale_alpha(theme.muted_fg, 0.42)),
                None,
                clip,
            );
        }
    }

    // New tab (+) button right after last tab (or pinned at right edge of clip when overflowing).
    let plus_icon_sz = scale_px(14, dpi).max(1) as u32;
    draw_icon_button(
        pm,
        layout.new_tab_btn,
        IconId::Plus,
        plus_icon_sz,
        state.hovered_target == HitTarget::NewTab,
        false,
        hover_a,
        theme,
        pal,
        ctrl_r,
        strip,
        icons,
    );

    // Flush-right window caption buttons.
    let win_icon_sz = scale_px(13, dpi).max(1) as u32;
    draw_window_button(
        pm,
        layout.win_min_btn,
        IconId::WinMin,
        win_icon_sz,
        state.hovered_target == HitTarget::WinMin,
        false,
        hover_a,
        theme,
        pal,
        strip,
        icons,
    );
    draw_window_button(
        pm,
        layout.win_max_btn,
        if state.is_maximized {
            IconId::WinRestore
        } else {
            IconId::WinMax
        },
        win_icon_sz,
        state.hovered_target == HitTarget::WinMax,
        false,
        hover_a,
        theme,
        pal,
        strip,
        icons,
    );
    draw_window_button(
        pm,
        layout.win_close_btn,
        IconId::WinClose,
        win_icon_sz,
        state.hovered_target == HitTarget::WinClose,
        true,
        hover_a,
        theme,
        pal,
        strip,
        icons,
    );
}


pub(super) fn draw_left_rail(
    pm: &mut tiny_skia::PixmapMut<'_>,
    state: &ChromeRenderState<'_>,
    pal: &ChromePalette,
    dpi: f32,
    icons: &mut IconCache,
    text: &mut TextPainter,
) {
    let layout = state.layout;
    let theme = state.theme;
    let rail = layout.left_rail;
    let ctrl_r = theme.ctrl_radius * dpi;

    if pal.is_glass {
        fill_rect_linear_v(pm, rail, pal.rail_bg_top, pal.rail_bg_bot);
        let top_glow_r = (rail.w as f32 * 2.2).max(140.0);
        fill_radial_glow_mode(
            pm,
            rail,
            rail.x as f32 + rail.w as f32 * 0.35,
            rail.y as f32 + 28.0,
            top_glow_r,
            scale_alpha(pal.ambient_glow, 0.48),
            pal.use_transparent_glass,
        );
        fill_radial_glow_mode(
            pm,
            rail,
            rail.x as f32 + rail.w as f32 * 0.55,
            rail.bottom() as f32 - 36.0,
            top_glow_r * 0.85,
            scale_alpha(pal.secondary_glow, 0.38),
            pal.use_transparent_glass,
        );
    } else if pal.is_swiss {
        fill_rect(pm, rail, pal.base_bg);
    } else {
        fill_rect(pm, rail, pal.surface_eff);
    }
    let sep = Rect::new(rail.right() - 1, rail.y, 1, rail.h);
    fill_rect(pm, sep, pal.border_eff);

    // Strictly clip all tab rows inside `tab_list_clip`.
    let split_active = is_split_active(layout);
    let hover_a = state.motion.hover_alpha.clamp(0.0, 1.0);
    let label_a = state.motion.sidebar_label_alpha.clamp(0.0, 1.0);
    let tab_pulse = state.motion.tab_switch_pulse.clamp(0.0, 1.0);
    let gliding_indicator_y = state.motion.active_tab_indicator_pos;
    let icon_sz = tab_favicon_slot_px(dpi);
    let clip = layout.tab_list_clip;
    if !clip.is_empty() {
        let close_icon_sz = scale_px(12, dpi).max(1) as u32;
        let mute_icon_sz = scale_px(11, dpi).max(1) as u32;
        let bar_w = scale_px(3, dpi).max(2);
        let full_tab_h = scale_px(TAB_ROW_HEIGHT_LOGICAL, dpi).max(1);
        let full_close_sz = scale_px(18, dpi).max(1);
        let full_mute_sz = scale_px(MUTE_BTN_SIZE_LOGICAL, dpi).max(12);
        let full_collapsed_mute_sz = scale_px(13, dpi).max(10);
        let mut has_primary_visible = false;

        // Render colored Tab Group headers in Left Rail.
        for &(group_id, raw_gr) in &layout.tab_group_rects {
            let gr = intersect_rect(raw_gr, clip);
            if gr.is_empty() {
                continue;
            }
            let Some(group) = state.tab_groups.iter().find(|g| g.id == group_id) else {
                continue;
            };
            let (dot_col, pill_bg, pill_border, label_fg) = tab_group_palette(group.color, theme);
            let hovered = state.hovered_target == HitTarget::TabGroupHeader(group_id);
            let bg = if hovered {
                mix_color(pill_bg, pal.hover_eff, 0.35 * hover_a)
            } else {
                pill_bg
            };
            let stroke_w = if theme.id == ThemeId::SwissNewsprint {
                (1.3 * dpi).max(1.2)
            } else {
                1.0
            };
            let pill_r = if pal.is_swiss && theme.id != ThemeId::SwissNewsprint {
                2.0 * dpi
            } else {
                (theme.ctrl_radius * dpi).min(gr.h as f32 * 0.45)
            };
            draw_rounded_rect_clipped(pm, gr, pill_r, Some(bg), Some((pill_border, stroke_w)), clip);
            let member_count = state
                .tabs
                .iter()
                .filter(|t| t.group_id == Some(group_id) && !t.pinned)
                .count();
            if state.sidebar_expanded && gr.w >= scale_px(76, dpi) {
                let dot_sz = scale_px(7, dpi).max(5);
                let dx = gr.x + scale_px(7, dpi);
                let dy = gr.y + (gr.h - dot_sz) / 2;
                draw_rounded_rect_clipped(
                    pm,
                    Rect::new(dx, dy, dot_sz, dot_sz),
                    dot_sz as f32 * 0.5,
                    Some(dot_col),
                    None,
                    clip,
                );
                let chev_sz = scale_px(10, dpi).max(8) as u32;
                let chev_x = (gr.right() - scale_px(5, dpi) - chev_sz as i32).max(dx + dot_sz);
                let tx = dx + dot_sz + scale_px(5, dpi);
                let tw = (chev_x - scale_px(3, dpi) - tx).max(0);
                if tw > 0 && label_a > 0.01 {
                    let lbl = if group.collapsed {
                        format!("{} ({})", group.name, member_count)
                    } else {
                        group.name.clone()
                    };
                    text.draw_line(
                        pm,
                        &lbl,
                        Rect::new(tx, gr.y, tw, gr.h),
                        10.2 * dpi,
                        scale_alpha(label_fg, label_a),
                        false,
                        true,
                        TextAlign::Left,
                        clip,
                    );
                }
                if chev_x + chev_sz as i32 <= gr.right() && label_a > 0.01 {
                    let cy = gr.y + (gr.h - chev_sz as i32) / 2;
                    if group.collapsed {
                        text.draw_line(
                            pm,
                            "›",
                            Rect::new(chev_x, gr.y, chev_sz as i32, gr.h),
                            11.0 * dpi,
                            scale_alpha(label_fg, label_a),
                            false,
                            true,
                            TextAlign::Center,
                            clip,
                        );
                    } else {
                        draw_icon(
                            pm,
                            icons,
                            IconId::ChevronDown,
                            chev_sz,
                            label_fg,
                            chev_x,
                            cy,
                            clip,
                            0.85 * label_a,
                        );
                    }
                }
            } else if group.collapsed {
                let cnt = member_count.min(99).to_string();
                text.draw_line(
                    pm,
                    &cnt,
                    gr,
                    9.5 * dpi,
                    label_fg,
                    true,
                    true,
                    TextAlign::Center,
                    clip,
                );
            } else {
                let dot_sz = scale_px(8, dpi).max(6);
                let dx = gr.x + (gr.w - dot_sz) / 2;
                let dy = gr.y + (gr.h - dot_sz) / 2;
                draw_rounded_rect_clipped(
                    pm,
                    Rect::new(dx, dy, dot_sz, dot_sz),
                    dot_sz as f32 * 0.5,
                    Some(dot_col),
                    None,
                    clip,
                );
            }
        }

        for &(tab_id, raw_tab_rect, raw_close_rect) in &layout.tab_rects {
            let tab_rect = intersect_rect(raw_tab_rect, clip);
            if tab_rect.is_empty() {
                continue;
            }
            // Reconstruct full unclipped row geometry so partially scrolled rows slide smoothly
            // behind `tab_list_clip` without squishing pills, icons, or text.
            let unclipped_tab = unclipped_row_rect(tab_rect, clip, full_tab_h);
            let close_rect = intersect_rect(raw_close_rect, tab_rect);
            let tab = state.tabs.iter().find(|t| t.id == tab_id);
            let lifecycle = tab.map_or(TabLifecycleState::BackgroundLive, |t| t.lifecycle);
            let is_sleeping = lifecycle == TabLifecycleState::Sleeping;
            let is_primary_active = tab_id == state.active_tab_id;
            let is_visible_in_split = split_active && lifecycle == TabLifecycleState::Active;
            let is_active = is_primary_active || is_visible_in_split;
            let is_close_hovered = state.hovered_target == HitTarget::TabClose(tab_id);
            let is_mute_hovered = state.hovered_target == HitTarget::TabMute(tab_id);
            let is_hovered = state.hovered_target == HitTarget::Tab(tab_id)
                || is_close_hovered
                || is_mute_hovered;
            let is_dragged = state.dragging_tab_id == Some(tab_id);

            if is_active {
                let border = if is_primary_active {
                    if pal.is_swiss {
                        pal.border_eff
                    } else {
                        pal.accent_border_eff
                    }
                } else {
                    pal.border_eff
                };
                if pal.is_glass {
                    let (fill_top, fill_bot) = pill_sheen(pal.tab_active_eff, pal, 0.095);
                    draw_glass_pill_clipped(
                        pm,
                        unclipped_tab,
                        ctrl_r,
                        fill_top,
                        fill_bot,
                        pal.specular_top,
                        border,
                        1.0,
                        clip,
                    );
                    if is_primary_active && tab_pulse > 0.005 {
                        draw_rounded_rect_clipped(
                            pm,
                            unclipped_tab,
                            ctrl_r,
                            Some(scale_alpha(pal.accent, 0.16 * tab_pulse)),
                            Some((scale_alpha(theme.accent, 0.35 * tab_pulse), 1.0)),
                            clip,
                        );
                    }
                } else {
                    let active_border = if is_primary_active && tab_pulse > 0.005 {
                        mix_color_alpha(border, theme.accent, tab_pulse * 0.85)
                    } else {
                        border
                    };
                    draw_rounded_rect_clipped(
                        pm,
                        unclipped_tab,
                        ctrl_r,
                        Some(pal.tab_active_eff),
                        Some((active_border, 1.0)),
                        clip,
                    );
                    if is_primary_active && tab_pulse > 0.005 {
                        draw_rounded_rect_clipped(
                            pm,
                            unclipped_tab,
                            ctrl_r,
                            Some(scale_alpha(pal.accent, 0.11 * tab_pulse)),
                            None,
                            clip,
                        );
                    }
                }
                if is_primary_active && gliding_indicator_y.is_some() {
                    has_primary_visible = true;
                } else {
                    let bar_h = if pal.is_swiss {
                        unclipped_tab.h
                    } else {
                        (unclipped_tab.h - scale_px(10, dpi))
                            .max(4)
                            .min(unclipped_tab.h)
                    };
                    let accent_bar = Rect::new(
                        unclipped_tab.x,
                        unclipped_tab.y + (unclipped_tab.h - bar_h) / 2,
                        bar_w.min(unclipped_tab.w),
                        bar_h,
                    );
                    if pal.is_glass && is_primary_active {
                        let glow_bar = Rect::new(
                            accent_bar.x,
                            accent_bar.y - 1,
                            accent_bar.w + scale_px(2, dpi).max(2),
                            accent_bar.h + 2,
                        );
                        let glow_alpha = if is_primary_active {
                            (0.28 + 0.32 * tab_pulse).clamp(0.0, 1.0)
                        } else {
                            0.28
                        };
                        draw_rounded_rect_clipped(
                            pm,
                            glow_bar,
                            glow_bar.w as f32 * 0.5,
                            Some(scale_alpha(pal.accent, glow_alpha)),
                            None,
                            clip,
                        );
                    }
                    let ind_r = if pal.is_swiss { 0.0 } else { bar_w as f32 * 0.5 };
                    let ind_color = if is_primary_active {
                        theme.accent
                    } else {
                        scale_alpha(theme.accent, 0.45)
                    };
                    draw_rounded_rect_clipped(
                        pm,
                        accent_bar,
                        ind_r,
                        Some(ind_color),
                        None,
                        clip,
                    );
                }
            } else if is_hovered {
                if pal.is_glass {
                    let (fill_top, fill_bot) = pill_sheen(pal.hover_eff, pal, 0.06);
                    draw_glass_pill_clipped(
                        pm,
                        unclipped_tab,
                        ctrl_r,
                        scale_alpha(fill_top, hover_a),
                        scale_alpha(fill_bot, hover_a),
                        scale_alpha(pal.specular_top, 0.72 * hover_a),
                        scale_alpha(pal.border_eff, hover_a),
                        1.0,
                        clip,
                    );
                } else {
                    draw_rounded_rect_clipped(
                        pm,
                        unclipped_tab,
                        ctrl_r,
                        Some(scale_alpha(pal.hover_eff, hover_a)),
                        None,
                        clip,
                    );
                }
            }
            if is_dragged {
                if state.drag_detach_ready || state.drag_merge_ready {
                    let halo = Rect::new(
                        unclipped_tab.x - 1,
                        unclipped_tab.y - 1,
                        unclipped_tab.w + 2,
                        unclipped_tab.h + 2,
                    );
                    draw_rounded_rect_clipped(
                        pm,
                        halo,
                        ctrl_r + 1.0,
                        None,
                        Some((scale_alpha(theme.accent, 0.45), (2.2 * dpi).max(2.0))),
                        clip,
                    );
                    draw_dashed_rounded_rect_clipped(
                        pm,
                        unclipped_tab,
                        ctrl_r,
                        Some(scale_alpha(theme.accent, 0.22)),
                        (theme.accent, (1.8 * dpi).max(1.5), 4.0 * dpi, 3.0 * dpi),
                        clip,
                    );
                } else {
                    let halo = Rect::new(
                        unclipped_tab.x - 1,
                        unclipped_tab.y - 1,
                        unclipped_tab.w + 2,
                        unclipped_tab.h + 2,
                    );
                    draw_rounded_rect_clipped(
                        pm,
                        halo,
                        ctrl_r + 1.0,
                        None,
                        Some((scale_alpha(theme.accent, 0.34), (2.0 * dpi).max(2.0))),
                        clip,
                    );
                    draw_rounded_rect_clipped(
                        pm,
                        unclipped_tab,
                        ctrl_r,
                        Some(scale_alpha(theme.accent, 0.14)),
                        Some((theme.accent, (1.5 * dpi).max(1.5))),
                        clip,
                    );
                }
            }

            // Colored vertical group rail bar for grouped tabs in Left Rail.
            if let Some(grp_col) = tab
                .and_then(|t| t.group_id)
                .and_then(|gid| state.tab_groups.iter().find(|g| g.id == gid))
                .map(|g| tab_group_palette(g.color, theme).0)
            {
                let g_w = scale_px(3, dpi).max(2);
                let g_inset = scale_px(4, dpi);
                let g_h = (unclipped_tab.h - 2 * g_inset).max(4);
                let g_x = if is_active {
                    unclipped_tab.right() - g_w
                } else {
                    unclipped_tab.x
                };
                let g_bar = Rect::new(g_x, unclipped_tab.y + g_inset, g_w, g_h);
                draw_rounded_rect_clipped(pm, g_bar, g_w as f32 * 0.5, Some(grp_col), None, clip);
            }

            let is_home_tab = tab.is_some_and(|t| t.url.eq_ignore_ascii_case(HOME_PAGE_URL));
            let favicon = if is_home_tab {
                None
            } else {
                state.tab_favicons.get(&tab_id)
            };
            let fallback_icon = if is_home_tab {
                IconId::Home
            } else if is_sleeping {
                IconId::Sleep
            } else {
                IconId::Globe
            };
            let icon_tint = if is_active {
                theme.fg
            } else {
                theme.muted_fg
            };
            let opacity = if is_sleeping { SLEEP_OPACITY } else { 1.0 };
            let tab_num = state
                .tabs
                .iter()
                .position(|t| t.id == tab_id)
                .unwrap_or(0)
                + 1;
            let idx_label = format!("{tab_num:02}");
            let (ix, iy) = if state.sidebar_expanded {
                let pad_x = scale_px(9, dpi);
                let icon_x = if pal.is_swiss && unclipped_tab.w >= scale_px(108, dpi) {
                    let idx_w = scale_px(if tab_num >= 100 { 25 } else { 18 }, dpi);
                    let gap = scale_px(3, dpi);
                    let idx_rect = Rect::new(
                        unclipped_tab.x + pad_x,
                        unclipped_tab.y,
                        idx_w,
                        unclipped_tab.h,
                    );
                    let idx_fg = if is_primary_active {
                        theme.accent
                    } else {
                        theme.muted_fg
                    };
                    if label_a > 0.01 {
                        text.draw_line(
                            pm,
                            &idx_label,
                            idx_rect,
                            9.5 * dpi,
                            scale_alpha(idx_fg, label_a),
                            true,
                            is_primary_active,
                            TextAlign::Left,
                            clip,
                        );
                    }
                    let shift = ((idx_w + gap) as f32 * label_a).round() as i32;
                    unclipped_tab.x + pad_x + shift
                } else {
                    unclipped_tab.x + pad_x
                };
                (
                    icon_x,
                    unclipped_tab.y + (unclipped_tab.h - icon_sz as i32) / 2,
                )
            } else {
                (
                    unclipped_tab.x + (unclipped_tab.w - icon_sz as i32) / 2,
                    unclipped_tab.y + (unclipped_tab.h - icon_sz as i32) / 2,
                )
            };
            let is_collapsed_swiss_index =
                pal.is_swiss && !state.sidebar_expanded && !is_home_tab && favicon.is_none();
            if let Some(fav_pm) = favicon {
                blit_favicon_clipped(pm, fav_pm, ix, iy, icon_sz, clip, opacity);
            } else if is_collapsed_swiss_index {
                let idx_color = if is_sleeping {
                    theme.muted_fg
                } else if is_primary_active {
                    theme.accent
                } else if is_active {
                    theme.fg
                } else {
                    theme.muted_fg
                };
                text.draw_line(
                    pm,
                    &idx_label,
                    unclipped_tab,
                    11.0 * dpi,
                    idx_color,
                    true,
                    is_primary_active,
                    TextAlign::Center,
                    clip,
                );
            } else {
                draw_icon(pm, icons, fallback_icon, icon_sz, icon_tint, ix, iy, clip, opacity);
            }

            let mute_rect = layout
                .tab_mute_rects
                .iter()
                .find(|&&(id, _)| id == tab_id)
                .map_or(Rect::ZERO, |&(_, r)| intersect_rect(r, tab_rect));
            let show_mute = !mute_rect.is_empty()
                && tab.is_some_and(|t| t.muted || t.playing_audio);

            let show_audio = tab.is_some_and(|t| t.playing_audio);
            let show_pinned = tab.is_some_and(|t| t.pinned);
            let row_bg = if is_active {
                pal.tab_active_eff
            } else if is_hovered {
                pal.hover_eff
            } else if pal.is_swiss {
                pal.base_bg
            } else {
                pal.surface_eff
            };

            if show_audio && !show_mute && !show_pinned {
                let dot_sz = scale_px(6, dpi).max(4);
                let ring_pad = scale_px(1, dpi).max(1);
                let outer_sz = dot_sz + ring_pad * 2;
                let (dot_x, dot_y) = if is_collapsed_swiss_index {
                    (
                        unclipped_tab.right() - dot_sz - scale_px(2, dpi),
                        unclipped_tab.bottom() - dot_sz - scale_px(2, dpi),
                    )
                } else {
                    (
                        ix + icon_sz as i32 - dot_sz + scale_px(2, dpi),
                        iy + icon_sz as i32 - dot_sz + scale_px(2, dpi),
                    )
                };
                let ring_rect =
                    Rect::new(dot_x - ring_pad, dot_y - ring_pad, outer_sz, outer_sz);
                draw_rounded_rect_clipped(
                    pm,
                    ring_rect,
                    outer_sz as f32 * 0.5,
                    Some(row_bg),
                    None,
                    clip,
                );
                let dot_rect = Rect::new(dot_x, dot_y, dot_sz, dot_sz);
                draw_rounded_rect_clipped(
                    pm,
                    dot_rect,
                    dot_sz as f32 * 0.5,
                    Some(theme.accent),
                    None,
                    clip,
                );
            }

            // Sleeping badge overlay when tab has a real favicon.
            if is_sleeping && favicon.is_some() && !(show_pinned && !state.sidebar_expanded) {
                let sleep_icon_sz = scale_px(9, dpi).max(8) as u32;
                let badge_sz = sleep_icon_sz as i32 + scale_px(2, dpi);
                let bx = ix + icon_sz as i32 - badge_sz + scale_px(3, dpi);
                let by = iy + icon_sz as i32 - badge_sz + scale_px(3, dpi);
                let badge_r = Rect::new(bx, by, badge_sz, badge_sz);
                draw_rounded_rect_clipped(
                    pm,
                    badge_r,
                    badge_sz as f32 * 0.5,
                    Some(row_bg),
                    None,
                    clip,
                );
                let sx = bx + (badge_sz - sleep_icon_sz as i32) / 2;
                let sy = by + (badge_sz - sleep_icon_sz as i32) / 2;
                draw_icon(
                    pm,
                    icons,
                    IconId::Sleep,
                    sleep_icon_sz,
                    theme.muted_fg,
                    sx,
                    sy,
                    clip,
                    1.0,
                );
            }

            if state.sidebar_expanded {
                let show_close = !show_pinned
                    && !close_rect.is_empty()
                    && (is_primary_active || is_hovered || is_close_hovered || is_mute_hovered);
                let unclipped_close = Rect::new(
                    unclipped_tab.right() - scale_px(6, dpi) - full_close_sz,
                    unclipped_tab.y + (unclipped_tab.h - full_close_sz) / 2,
                    full_close_sz,
                    full_close_sz,
                );
                let unclipped_mute = Rect::new(
                    if !close_rect.is_empty() {
                        unclipped_close.x - scale_px(2, dpi) - full_mute_sz
                    } else {
                        unclipped_tab.right() - scale_px(6, dpi) - full_mute_sz
                    },
                    unclipped_tab.y + (unclipped_tab.h - full_mute_sz) / 2,
                    full_mute_sz,
                    full_mute_sz,
                );
                let pin_icon_sz = scale_px(11, dpi).max(9) as u32;
                let pin_x = if show_mute {
                    unclipped_mute.x - scale_px(4, dpi) - pin_icon_sz as i32
                } else {
                    unclipped_tab.right() - scale_px(8, dpi) - pin_icon_sz as i32
                };
                let title_right = if show_pinned {
                    pin_x - scale_px(4, dpi)
                } else if show_mute {
                    unclipped_mute.x - scale_px(4, dpi)
                } else if show_close {
                    unclipped_close.x - scale_px(4, dpi)
                } else {
                    unclipped_tab.right() - scale_px(8, dpi)
                };
                let title_x = ix + icon_sz as i32 + scale_px(7, dpi);
                let title_w = (title_right - title_x).max(0);
                if title_w > 0 && label_a > 0.01 {
                    let title = tab.map_or("", |t| t.title.as_str());
                    let text_color = if is_sleeping {
                        theme.muted_fg
                    } else if is_active {
                        theme.fg
                    } else {
                        theme.muted_fg
                    };
                    let title_rect = Rect::new(title_x, unclipped_tab.y, title_w, unclipped_tab.h);
                    text.draw_line(
                        pm,
                        title,
                        title_rect,
                        11.5 * dpi,
                        scale_alpha(text_color, label_a),
                        false,
                        is_primary_active,
                        TextAlign::Left,
                        clip,
                    );
                }

                if show_pinned && label_a > 0.01 {
                    let pin_y = unclipped_tab.y + (unclipped_tab.h - pin_icon_sz as i32) / 2;
                    draw_icon(
                        pm,
                        icons,
                        IconId::Pin,
                        pin_icon_sz,
                        theme.accent,
                        pin_x,
                        pin_y,
                        clip,
                        label_a,
                    );
                }

                if show_mute {
                    let is_muted = tab.is_some_and(|t| t.muted);
                    if is_mute_hovered {
                        draw_rounded_rect_clipped(
                            pm,
                            unclipped_mute,
                            unclipped_mute.h as f32 * 0.5,
                            Some(scale_alpha(pal.hover_eff, hover_a)),
                            None,
                            clip,
                        );
                    }
                    let mute_tint = if is_muted {
                        theme.danger_fg()
                    } else {
                        theme.accent
                    };
                    let mx = unclipped_mute.x + (unclipped_mute.w - mute_icon_sz as i32) / 2;
                    let my = unclipped_mute.y + (unclipped_mute.h - mute_icon_sz as i32) / 2;
                    draw_icon(
                        pm,
                        icons,
                        if is_muted { IconId::Mute } else { IconId::Audio },
                        mute_icon_sz,
                        mute_tint,
                        mx,
                        my,
                        clip,
                        1.0,
                    );
                }

                if show_close {
                    if is_close_hovered {
                        draw_rounded_rect_clipped(
                            pm,
                            unclipped_close,
                            4.0 * dpi,
                            Some(scale_alpha(pal.hover_eff, hover_a)),
                            None,
                            clip,
                        );
                    }
                    let cx = unclipped_close.x + (unclipped_close.w - close_icon_sz as i32) / 2;
                    let cy = unclipped_close.y + (unclipped_close.h - close_icon_sz as i32) / 2;
                    let close_tint = if is_close_hovered {
                        mix_color(theme.muted_fg, theme.fg, hover_a)
                    } else {
                        theme.muted_fg
                    };
                    draw_icon(
                        pm,
                        icons,
                        IconId::Close,
                        close_icon_sz,
                        close_tint,
                        cx,
                        cy,
                        clip,
                        1.0,
                    );
                }
            } else {
                if show_pinned {
                    let pin_icon_sz = scale_px(9, dpi).max(8) as u32;
                    let badge_sz = pin_icon_sz as i32 + scale_px(2, dpi);
                    let bx = unclipped_tab.right() - badge_sz - scale_px(1, dpi);
                    let by = unclipped_tab.bottom() - badge_sz - scale_px(1, dpi);
                    let badge_r = Rect::new(bx, by, badge_sz, badge_sz);
                    draw_rounded_rect_clipped(
                        pm,
                        badge_r,
                        badge_sz as f32 * 0.5,
                        Some(row_bg),
                        None,
                        clip,
                    );
                    let px = bx + (badge_sz - pin_icon_sz as i32) / 2;
                    let py = by + (badge_sz - pin_icon_sz as i32) / 2;
                    draw_icon(pm, icons, IconId::Pin, pin_icon_sz, theme.accent, px, py, clip, 1.0);
                }
                if show_mute {
                    let unclipped_mute = Rect::new(
                        unclipped_tab.right() - full_collapsed_mute_sz,
                        unclipped_tab.y,
                        full_collapsed_mute_sz,
                        full_collapsed_mute_sz,
                    );
                    let is_muted = tab.is_some_and(|t| t.muted);
                    let badge_bg = if is_mute_hovered {
                        pal.hover_eff
                    } else if is_active {
                        pal.tab_active_eff
                    } else {
                        pal.surface_eff
                    };
                    draw_rounded_rect_clipped(
                        pm,
                        unclipped_mute,
                        unclipped_mute.h as f32 * 0.5,
                        Some(badge_bg),
                        Some((pal.border_eff, 1.0)),
                        clip,
                    );
                    let mute_tint = if is_muted {
                        theme.danger_fg()
                    } else {
                        theme.accent
                    };
                    let mx = unclipped_mute.x + (unclipped_mute.w - mute_icon_sz as i32) / 2;
                    let my = unclipped_mute.y + (unclipped_mute.h - mute_icon_sz as i32) / 2;
                    draw_icon(
                        pm,
                        icons,
                        if is_muted { IconId::Mute } else { IconId::Audio },
                        mute_icon_sz,
                        mute_tint,
                        mx,
                        my,
                        clip,
                        1.0,
                    );
                }
            }
        }

        if let Some(ind_cy) = gliding_indicator_y {
            if has_primary_visible {
                let glide_h = if pal.is_swiss {
                    full_tab_h.min(clip.h)
                } else {
                    scale_px(18, dpi).max(6).min(clip.h)
                };
                let bar_y = ind_cy.round() as i32 - glide_h / 2;
                let accent_bar = Rect::new(clip.x, bar_y, bar_w.min(clip.w), glide_h);
                if !intersect_rect(accent_bar, clip).is_empty() {
                    if pal.is_glass {
                        let glow_bar = Rect::new(
                            accent_bar.x,
                            accent_bar.y - 1,
                            accent_bar.w + scale_px(2, dpi).max(2),
                            accent_bar.h + 2,
                        );
                        draw_rounded_rect_clipped(
                            pm,
                            glow_bar,
                            glow_bar.w as f32 * 0.5,
                            Some(scale_alpha(pal.accent, (0.28 + 0.32 * tab_pulse).clamp(0.0, 1.0))),
                            None,
                            clip,
                        );
                    }
                    let ind_r = if pal.is_swiss { 0.0 } else { bar_w as f32 * 0.5 };
                    draw_rounded_rect_clipped(
                        pm,
                        accent_bar,
                        ind_r,
                        Some(theme.accent),
                        None,
                        clip,
                    );
                }
            }
        }

        // Crisp 2px glowing horizontal accent insertion bar during tab drag in Left Rail
        // (hidden when cursor is pulled out into tear-off detach or cross-window merge mode).
        if !state.drag_detach_ready && !state.drag_merge_ready {
            if let Some(slot) = state.drag_insert_slot {
                let bar_h = scale_px(2, dpi).max(2);
                if let Some(ins_y) =
                    resolve_drag_insert_pos(&layout.tab_rects, slot, clip, bar_h, false)
                {
                    let pad_x = scale_px(4, dpi);
                    let ins_w = (clip.w - 2 * pad_x).max(8);
                    let ins_x = clip.x + pad_x;
                    let glow_rect = Rect::new(ins_x - 1, ins_y - 1, ins_w + 2, bar_h + 2);
                    draw_rounded_rect_clipped(
                        pm,
                        glow_rect,
                        (bar_h as f32 + 2.0) * 0.5,
                        Some(scale_alpha(theme.accent, 0.32)),
                        None,
                        clip,
                    );
                    draw_rounded_rect_clipped(
                        pm,
                        Rect::new(ins_x, ins_y, ins_w, bar_h),
                        bar_h as f32 * 0.5,
                        Some(theme.accent),
                        None,
                        clip,
                    );
                }
            }
        }
        // Glowing accent drop-zone border when another AnvilBrowser window drags a tab over us.
        if state.external_tab_drop_target && !clip.is_empty() {
            let inset = scale_px(2, dpi).max(1);
            let zone = Rect::new(
                clip.x + inset,
                clip.y + inset,
                (clip.w - 2 * inset).max(4),
                (clip.h - 2 * inset).max(4),
            );
            let zone_r = (theme.ctrl_radius * dpi).min(8.0 * dpi);
            let halo = Rect::new(
                (zone.x - 1).max(clip.x),
                (zone.y - 1).max(clip.y),
                (zone.w + 2).min(clip.w),
                (zone.h + 2).min(clip.h),
            );
            draw_rounded_rect_clipped(
                pm,
                halo,
                zone_r + 1.0,
                Some(scale_alpha(theme.accent, 0.14)),
                Some((scale_alpha(theme.accent, 0.42), (3.0 * dpi).max(2.5))),
                clip,
            );
            let border_col = if theme.id == crate::theme::ThemeId::SwissNewsprint {
                theme.fg
            } else {
                theme.accent
            };
            draw_rounded_rect_clipped(
                pm,
                zone,
                zone_r,
                None,
                Some((border_col, (2.0 * dpi).max(1.8))),
                clip,
            );
        }

        // Subtle vertical overflow fade masks + thin scroll thumb along rail right gutter.
        if layout.max_tab_scroll > 0 {
            let fade_h = scale_px(18, dpi).min(clip.h / 3);
            if state.tab_scroll_offset > 0 && fade_h > 0 {
                let top_c = pal.rail_bg_top;
                fill_rect_linear_v_mode(
                    pm,
                    Rect::new(clip.x, clip.y, clip.w, fade_h),
                    top_c,
                    Color::rgba(top_c.r, top_c.g, top_c.b, 0),
                    pal.use_transparent_glass,
                );
            }
            if state.tab_scroll_offset < layout.max_tab_scroll && fade_h > 0 {
                let bot_c = pal.rail_bg_bot;
                fill_rect_linear_v_mode(
                    pm,
                    Rect::new(clip.x, clip.bottom() - fade_h, clip.w, fade_h),
                    Color::rgba(bot_c.r, bot_c.g, bot_c.b, 0),
                    bot_c,
                    pal.use_transparent_glass,
                );
            }
            let gutter_w = rail.right() - 1 - clip.right();
            if gutter_w >= 3 {
                let thumb_w = scale_px(2, dpi).max(2).min(gutter_w - 1);
                let thumb_x = clip.right() + ((gutter_w - thumb_w) / 2).max(1);
                let total_h = (clip.h + layout.max_tab_scroll).max(1);
                let max_thumb_h = (clip.h as f32).max(1.0);
                let min_thumb_h = (scale_px(24, dpi) as f32).min(max_thumb_h);
                let thumb_h = ((clip.h as f32 / total_h as f32) * clip.h as f32)
                    .round()
                    .clamp(min_thumb_h, max_thumb_h) as i32;
                let travel = (clip.h - thumb_h).max(0);
                let ratio = state.tab_scroll_offset.clamp(0, layout.max_tab_scroll) as f32
                    / layout.max_tab_scroll as f32;
                let thumb_y = clip.y + (ratio * travel as f32).round() as i32;
                draw_rounded_rect_clipped(
                    pm,
                    Rect::new(thumb_x, thumb_y, thumb_w, thumb_h),
                    thumb_w as f32 * 0.5,
                    Some(scale_alpha(theme.muted_fg, 0.42)),
                    None,
                    rail,
                );
            }
        }
    }

    // Pinned `+ Yeni Sekme` button directly below `tab_list_clip` (never scrolls off-screen).
    let new_tab_rect = intersect_rect(layout.new_tab_btn, rail);
    if !new_tab_rect.is_empty() {
        let full_new_tab_h = scale_px(NEW_TAB_HEIGHT_LOGICAL, dpi).max(1);
        let unclipped_new_tab = Rect::new(
            new_tab_rect.x,
            new_tab_rect.y,
            new_tab_rect.w,
            new_tab_rect.h.max(full_new_tab_h.min(rail.bottom() - new_tab_rect.y)),
        );
        if layout.max_tab_scroll > 0 && new_tab_rect.y > rail.y {
            draw_hline_clipped(
                pm,
                new_tab_rect.x,
                new_tab_rect.right(),
                new_tab_rect.y - 1,
                scale_alpha(pal.border_eff, 0.75),
                rail,
            );
        }
        let hovered = state.hovered_target == HitTarget::NewTab;
        if hovered {
            draw_rounded_rect_clipped(
                pm,
                unclipped_new_tab,
                ctrl_r,
                Some(scale_alpha(pal.hover_eff, hover_a)),
                Some((scale_alpha(pal.border_eff, hover_a), 1.0)),
                rail,
            );
        }
        let plus_tint = if hovered {
            mix_color(theme.muted_fg, theme.fg, hover_a)
        } else {
            theme.muted_fg
        };
        if state.sidebar_expanded && unclipped_new_tab.w >= scale_px(90, dpi) {
            let ix = unclipped_new_tab.x + scale_px(9, dpi);
            let iy = unclipped_new_tab.y + (unclipped_new_tab.h - icon_sz as i32) / 2;
            draw_icon(pm, icons, IconId::Plus, icon_sz, plus_tint, ix, iy, rail, 1.0);
            let lx = ix + icon_sz as i32 + scale_px(7, dpi);
            let lw = (unclipped_new_tab.right() - scale_px(8, dpi) - lx).max(0);
            if lw > 0 && label_a > 0.01 {
                let label_rect =
                    Rect::new(lx, unclipped_new_tab.y, lw, unclipped_new_tab.h);
                text.draw_line(
                    pm,
                    "Yeni Sekme",
                    label_rect,
                    11.5 * dpi,
                    scale_alpha(plus_tint, label_a),
                    false,
                    false,
                    TextAlign::Left,
                    rail,
                );
            }
        } else {
            let ix = unclipped_new_tab.x + (unclipped_new_tab.w - icon_sz as i32) / 2;
            let iy = unclipped_new_tab.y + (unclipped_new_tab.h - icon_sz as i32) / 2;
            draw_icon(pm, icons, IconId::Plus, icon_sz, plus_tint, ix, iy, rail, 1.0);
        }
    }

    // Bottom workspace vector icons (+ short label when sidebar expanded and wide enough).
    for &(ws_id, ws_rect) in &layout.workspace_rects {
        if ws_rect.is_empty() {
            continue;
        }
        let is_active = ws_id == state.active_workspace_id;
        let is_drop_target = state.drag_hover_workspace == Some(ws_id);
        let is_hovered = state.hovered_target == HitTarget::Workspace(ws_id);
        let (fill, border, icon_tint, fg) = if is_drop_target {
            (
                pal.accent_soft_eff,
                theme.accent,
                theme.accent,
                theme.fg,
            )
        } else if is_active {
            (
                pal.accent_soft_eff,
                pal.accent_border_eff,
                theme.accent,
                theme.fg,
            )
        } else if is_hovered {
            (
                mix_color(pal.input_bg_eff, pal.hover_eff, hover_a),
                pal.border_eff,
                mix_color(theme.muted_fg, theme.fg, hover_a),
                mix_color(theme.muted_fg, theme.fg, hover_a),
            )
        } else {
            (
                pal.input_bg_eff,
                pal.border_eff,
                theme.muted_fg,
                theme.muted_fg,
            )
        };
        let (fill_top, fill_bot) = pill_sheen(
            fill,
            pal,
            if is_active || is_drop_target {
                0.095
            } else if is_hovered {
                0.04 + 0.02 * hover_a
            } else {
                0.04
            },
        );
        let spec = scale_alpha(
            pal.specular_top,
            if is_active || is_drop_target {
                1.0
            } else if is_hovered {
                0.45 + (0.78 - 0.45) * hover_a
            } else {
                0.45
            },
        );
        if is_drop_target {
            let halo = Rect::new(
                ws_rect.x - 1,
                ws_rect.y - 1,
                ws_rect.w + 2,
                ws_rect.h + 2,
            );
            draw_rounded_rect_clipped(
                pm,
                halo,
                ctrl_r + 1.0,
                None,
                Some((scale_alpha(theme.accent, 0.38), (2.2 * dpi).max(2.0))),
                rail,
            );
        }
        let stroke_w = if is_drop_target {
            (1.6 * dpi).max(1.5)
        } else {
            1.0
        };
        draw_glass_pill(pm, ws_rect, ctrl_r, fill_top, fill_bot, spec, border, stroke_w);

        let ws_name = state
            .workspaces
            .iter()
            .find(|w| w.id == ws_id)
            .map_or("", |w| w.name.as_str());
        let ws_icon = workspace_icon(ws_name);
        let ws_icon_sz = scale_px(if state.sidebar_expanded { 12 } else { 15 }, dpi).max(1) as u32;
        let label = short_workspace_label(ws_name);
        let show_label = state.sidebar_expanded
            && !label.is_empty()
            && ws_rect.w >= scale_px(46, dpi);
        if show_label {
            let pad_x = scale_px(4, dpi);
            let gap = scale_px(3, dpi);
            let ix = ws_rect.x + pad_x;
            let iy = ws_rect.y + (ws_rect.h - ws_icon_sz as i32) / 2;
            draw_icon(pm, icons, ws_icon, ws_icon_sz, icon_tint, ix, iy, ws_rect, 1.0);
            let tx = ix + ws_icon_sz as i32 + gap;
            let tw = (ws_rect.right() - pad_x - tx).max(0);
            if tw > 0 && label_a > 0.01 {
                let text_rect = Rect::new(tx, ws_rect.y, tw, ws_rect.h);
                text.draw_line(
                    pm,
                    label,
                    text_rect,
                    9.5 * dpi,
                    scale_alpha(fg, label_a),
                    false,
                    is_active,
                    TextAlign::Left,
                    ws_rect,
                );
            }
        } else {
            let ix = ws_rect.x + (ws_rect.w - ws_icon_sz as i32) / 2;
            let iy = ws_rect.y + (ws_rect.h - ws_icon_sz as i32) / 2;
            draw_icon(pm, icons, ws_icon, ws_icon_sz, icon_tint, ix, iy, ws_rect, 1.0);
        }

        // Cross-workspace audio indicator dot on top-right corner of workspace pill.
        if state.audio_workspace_ids.contains(&ws_id) {
            let dot_sz = scale_px(6, dpi).max(5);
            let ring = scale_px(1, dpi).max(1);
            let outer = dot_sz + ring * 2;
            let dx = (ws_rect.right() - dot_sz - scale_px(1, dpi)).max(ws_rect.x);
            let dy = ws_rect.y + scale_px(1, dpi);
            let cutout_bg = if pal.is_swiss { pal.base_bg } else { pal.surface_eff };
            draw_rounded_rect_clipped(
                pm,
                Rect::new(dx - ring, dy - ring, outer, outer),
                outer as f32 * 0.5,
                Some(cutout_bg),
                None,
                rail,
            );
            draw_rounded_rect_clipped(
                pm,
                Rect::new(dx, dy, dot_sz, dot_sz),
                dot_sz as f32 * 0.5,
                Some(theme.accent),
                None,
                rail,
            );
        }
    }

    // Bottom Settings button.
    if !layout.settings_btn.is_empty() {
        let srect = layout.settings_btn;
        let hovered = state.hovered_target == HitTarget::Settings;
        if hovered {
            if pal.is_glass {
                let (ft, fb) = pill_sheen(pal.hover_eff, pal, 0.065);
                draw_glass_pill_clipped(
                    pm,
                    srect,
                    ctrl_r,
                    scale_alpha(ft, hover_a),
                    scale_alpha(fb, hover_a),
                    scale_alpha(pal.specular_top, 0.72 * hover_a),
                    scale_alpha(pal.border_eff, hover_a),
                    1.0,
                    rail,
                );
            } else {
                draw_rounded_rect(pm, srect, ctrl_r, Some(scale_alpha(pal.hover_eff, hover_a)), None);
            }
        }
        let tint = if hovered {
            mix_color(theme.muted_fg, theme.fg, hover_a)
        } else {
            theme.muted_fg
        };
        let icon_sz = scale_px(15, dpi).max(1) as u32;
        if state.sidebar_expanded && srect.w >= scale_px(90, dpi) {
            let ix = srect.x + scale_px(9, dpi);
            let iy = srect.y + (srect.h - icon_sz as i32) / 2;
            draw_icon(pm, icons, IconId::Settings, icon_sz, tint, ix, iy, rail, 1.0);
            let lx = ix + icon_sz as i32 + scale_px(7, dpi);
            let lw = (srect.right() - scale_px(8, dpi) - lx).max(0);
            if lw > 0 && label_a > 0.01 {
                let label_rect = Rect::new(lx, srect.y, lw, srect.h);
                text.draw_line(
                    pm,
                    "Ayarlar",
                    label_rect,
                    11.5 * dpi,
                    scale_alpha(tint, label_a),
                    false,
                    false,
                    TextAlign::Left,
                    srect,
                );
            }
        } else {
            let ix = srect.x + (srect.w - icon_sz as i32) / 2;
            let iy = srect.y + (srect.h - icon_sz as i32) / 2;
            draw_icon(pm, icons, IconId::Settings, icon_sz, tint, ix, iy, rail, 1.0);
        }
    }
}
