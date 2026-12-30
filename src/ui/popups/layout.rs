

use crate::session::WorkspaceId;
use crate::ui::icons::IconId;
use crate::ui::layout::{scale_px, Rect};
use crate::ui::renderer::TextAlign;
use crate::url_input::extract_domain;

use super::*;

pub(super) fn download_item_height_logical(status: &str) -> i32 {
    match status {
        "in_progress" | "paused" => 78,
        "completed" => 64,
        _ => 46,
    }
}

pub(super) fn download_flyout_content_height(items: &[DownloadFlyoutItem]) -> i32 {
    if items.is_empty() {
        return 72;
    }
    let count = items.len().min(MAX_DOWNLOAD_FLYOUT_ITEMS);
    let mut total = 0i32;
    for (idx, item) in items.iter().take(count).enumerate() {
        if idx > 0 {
            total += 6;
        }
        total += download_item_height_logical(&item.status);
    }
    total
}

pub(super) fn format_download_flyout_subtitle(item: &DownloadFlyoutItem) -> String {
    match item.status.as_str() {
        "in_progress" => {
            if let Some(tot) = item.total_bytes.filter(|&t| t > 0) {
                let pct = item.progress_percent.unwrap_or_else(|| {
                    ((item.bytes_received.saturating_mul(100)) / tot).min(100) as u8
                });
                format!(
                    "{} / {} · %{}",
                    format_bytes_tr(item.bytes_received),
                    format_bytes_tr(tot),
                    pct
                )
            } else {
                format!("{} · İndiriliyor", format_bytes_tr(item.bytes_received))
            }
        }
        "paused" => {
            if let Some(tot) = item.total_bytes.filter(|&t| t > 0) {
                let pct = item.progress_percent.unwrap_or_else(|| {
                    ((item.bytes_received.saturating_mul(100)) / tot).min(100) as u8
                });
                format!(
                    "Duraklatıldı · {} / {} · %{}",
                    format_bytes_tr(item.bytes_received),
                    format_bytes_tr(tot),
                    pct
                )
            } else {
                "Duraklatıldı".to_string()
            }
        }
        "completed" => {
            if item.file_exists {
                "Tamamlandı".to_string()
            } else {
                "Tamamlandı (dosya taşınmış)".to_string()
            }
        }
        "interrupted" => "Kesildi".to_string(),
        other => other.to_string(),
    }
}

pub(super) fn safe_dpi(dpi_scale: f32) -> f32 {
    if dpi_scale.is_finite() {
        dpi_scale.clamp(1.0, 4.0)
    } else {
        1.0
    }
}

/// Computes the screen-space bounds for the non-activating tab hover preview card.
/// Places a DPI-scaled `248x174` card to the right of `tab_screen_rect` + `8px` gap
/// (or below `tab_screen_rect` when `below_anchor` is `true` for top-tabs mode),
/// flipping when near the monitor edge and clamping strictly inside `monitor_bounds`.
pub fn compute_hover_preview_rect_at(
    tab_screen_rect: Rect,
    monitor_bounds: Rect,
    dpi_scale: f32,
    below_anchor: bool,
) -> Rect {
    let dpi = safe_dpi(dpi_scale);
    let raw_w = scale_px(HOVER_CARD_WIDTH_LOGICAL, dpi);
    let raw_h = scale_px(HOVER_CARD_HEIGHT_LOGICAL, dpi);
    let gap = scale_px(HOVER_CARD_GAP_LOGICAL, dpi);

    if monitor_bounds.is_empty() {
        return if below_anchor {
            Rect::new(tab_screen_rect.x, tab_screen_rect.bottom() + gap, raw_w, raw_h)
        } else {
            Rect::new(tab_screen_rect.right() + gap, tab_screen_rect.y, raw_w, raw_h)
        };
    }

    let card_w = raw_w.min(monitor_bounds.w.max(1));
    let card_h = raw_h.min(monitor_bounds.h.max(1));

    if below_anchor {
        let max_x = (monitor_bounds.right() - card_w).max(monitor_bounds.x);
        let x = tab_screen_rect.x.clamp(monitor_bounds.x, max_x);
        let below_y = tab_screen_rect.bottom() + gap;
        let above_y = tab_screen_rect.y - gap - card_h;
        let pref_y = if below_y + card_h <= monitor_bounds.bottom() {
            below_y
        } else if above_y >= monitor_bounds.y {
            above_y
        } else {
            below_y
        };
        let max_y = (monitor_bounds.bottom() - card_h).max(monitor_bounds.y);
        let y = pref_y.clamp(monitor_bounds.y, max_y);
        return Rect::new(x, y, card_w, card_h);
    }

    let right_x = tab_screen_rect.right() + gap;
    let pref_x = if right_x + card_w <= monitor_bounds.right() {
        right_x
    } else {
        tab_screen_rect.x - gap - card_w
    };
    let max_x = (monitor_bounds.right() - card_w).max(monitor_bounds.x);
    let x = pref_x.clamp(monitor_bounds.x, max_x);

    let max_y = (monitor_bounds.bottom() - card_h).max(monitor_bounds.y);
    let y = tab_screen_rect.y.clamp(monitor_bounds.y, max_y);

    Rect::new(x, y, card_w, card_h)
}

/// Computes the screen-space bounds for the non-activating tab hover preview card
/// placed to the right of left-rail tabs.
pub fn compute_hover_preview_rect(
    tab_screen_rect: Rect,
    monitor_bounds: Rect,
    dpi_scale: f32,
) -> Rect {
    compute_hover_preview_rect_at(tab_screen_rect, monitor_bounds, dpi_scale, false)
}

pub fn tooltip_preferred_size(text: &str, dpi_scale: f32) -> (i32, i32) {
    let dpi = safe_dpi(dpi_scale);
    if let Some((line1, line2)) = text
        .split_once('\n')
        .filter(|(_, l2)| !l2.trim().is_empty())
    {
        let c1 = line1.trim().chars().count().clamp(1, 72) as f32;
        let c2 = line2.trim().chars().count().clamp(1, 84) as f32;
        let max_c = c1.max(c2 * 0.92);
        let w = ((max_c * 6.4 + 22.0) * dpi).round() as i32;
        return (w.clamp(scale_px(96, dpi), scale_px(360, dpi)), scale_px(44, dpi));
    }
    let single = text.split_once('\n').map_or(text, |(l1, _)| l1).trim();
    let char_count = single.chars().count().clamp(1, 72) as f32;
    let w = ((char_count * 6.4 + 20.0) * dpi).round() as i32;
    (w.clamp(scale_px(56, dpi), scale_px(320, dpi)), scale_px(28, dpi))
}

pub fn compute_tooltip_rect(
    anchor_screen_rect: Rect,
    tip_w: i32,
    tip_h: i32,
    monitor_bounds: Rect,
) -> Rect {
    compute_tooltip_rect_dpi(anchor_screen_rect, tip_w, tip_h, monitor_bounds, 1.0)
}

pub fn compute_tooltip_rect_dpi(
    anchor_screen_rect: Rect,
    tip_w: i32,
    tip_h: i32,
    monitor_bounds: Rect,
    dpi_scale: f32,
) -> Rect {
    let dpi = safe_dpi(dpi_scale);
    let raw_w = tip_w.max(1);
    let raw_h = tip_h.max(1);
    let gap = scale_px(6, dpi);
    if monitor_bounds.is_empty() {
        return Rect::new(anchor_screen_rect.x, anchor_screen_rect.bottom() + gap, raw_w, raw_h);
    }
    let w = raw_w.min(monitor_bounds.w.max(1));
    let h = raw_h.min(monitor_bounds.h.max(1));
    let max_x = (monitor_bounds.right() - w).max(monitor_bounds.x);
    let max_y = (monitor_bounds.bottom() - h).max(monitor_bounds.y);

    // Narrow vertical buttons hugging the left edge show tooltips to their right so the icon stays visible.
    if anchor_screen_rect.x - monitor_bounds.x < scale_px(72, dpi)
        && anchor_screen_rect.w <= scale_px(68, dpi)
    {
        let right_x = anchor_screen_rect.right() + gap;
        if right_x + w <= monitor_bounds.right() {
            let cy = anchor_screen_rect.y + (anchor_screen_rect.h - h) / 2;
            return Rect::new(right_x, cy.clamp(monitor_bounds.y, max_y), w, h);
        }
    }

    let cx = anchor_screen_rect.x + (anchor_screen_rect.w - w) / 2;
    let x = cx.clamp(monitor_bounds.x, max_x);
    let below_y = anchor_screen_rect.bottom() + gap;
    let above_y = anchor_screen_rect.y - gap - h;
    let y = if below_y + h <= monitor_bounds.bottom() {
        below_y
    } else if above_y >= monitor_bounds.y {
        above_y
    } else {
        below_y
    }
    .clamp(monitor_bounds.y, max_y);
    Rect::new(x, y, w, h)
}

pub fn status_pill_preferred_size(text: &str, max_viewport_w: i32, dpi_scale: f32) -> (i32, i32) {
    let dpi = safe_dpi(dpi_scale);
    let pad_outer = scale_px(8, dpi);
    let min_w = scale_px(64, dpi);
    let max_w = scale_px(460, dpi).min((max_viewport_w - pad_outer * 2).max(min_w));
    let chars = text.trim().chars().count().clamp(1, 96) as f32;
    let est_w = ((chars * 6.4 + 22.0) * dpi).ceil() as i32;
    let w = est_w.clamp(min_w, max_w.max(min_w));
    let h = scale_px(24, dpi);
    (w, h)
}

pub fn compute_status_pill_rect(
    viewport_screen_rect: Rect,
    pill_w: i32,
    pill_h: i32,
    dpi_scale: f32,
) -> Rect {
    let dpi = safe_dpi(dpi_scale);
    if viewport_screen_rect.is_empty() {
        return Rect::ZERO;
    }
    let pad = scale_px(8, dpi);
    let avail_w = (viewport_screen_rect.w - pad * 2).max(1);
    let avail_h = (viewport_screen_rect.h - pad * 2).max(1);
    let w = pill_w.clamp(1, avail_w);
    let h = pill_h.clamp(1, avail_h);
    let x = viewport_screen_rect.x + pad;
    let y = (viewport_screen_rect.bottom() - pad - h).max(viewport_screen_rect.y + pad);
    Rect::new(x, y, w, h)
}

/// Computes screen-space bounds for an anchored popup, dropping below `anchor_screen_rect`
/// when space permits, flipping above near the bottom edge, and clamping cleanly inside
/// `monitor_bounds`.
pub fn compute_anchored_popup_rect(
    anchor_screen_rect: Rect,
    popup_w: i32,
    popup_h: i32,
    monitor_bounds: Rect,
) -> Rect {
    let raw_w = popup_w.max(1);
    let raw_h = popup_h.max(1);
    let gap = ANCHOR_GAP_LOGICAL;

    if monitor_bounds.is_empty() {
        return Rect::new(
            anchor_screen_rect.x,
            anchor_screen_rect.bottom() + gap,
            raw_w,
            raw_h,
        );
    }

    let w = raw_w.min(monitor_bounds.w.max(1));
    let h = raw_h.min(monitor_bounds.h.max(1));

    let pref_x = if anchor_screen_rect.x + w <= monitor_bounds.right() {
        anchor_screen_rect.x
    } else {
        anchor_screen_rect.right() - w
    };
    let max_x = (monitor_bounds.right() - w).max(monitor_bounds.x);
    let x = pref_x.clamp(monitor_bounds.x, max_x);

    let below_y = anchor_screen_rect.bottom() + gap;
    let above_y = anchor_screen_rect.y - gap - h;
    let pref_y = if below_y + h <= monitor_bounds.bottom() {
        below_y
    } else if above_y >= monitor_bounds.y {
        above_y
    } else {
        below_y
    };
    let max_y = (monitor_bounds.bottom() - h).max(monitor_bounds.y);
    let y = pref_y.clamp(monitor_bounds.y, max_y);

    Rect::new(x, y, w, h)
}

/// Computes an anchor rect inside `viewport_rect` so `compute_anchored_popup_rect` positions
/// the screenshot preview card cleanly in the bottom-right corner with DPI-scaled margin.
pub fn compute_screenshot_preview_anchor(
    viewport_rect: Rect,
    popup_w: i32,
    popup_h: i32,
    dpi_scale: f32,
) -> Rect {
    let dpi = safe_dpi(dpi_scale);
    let margin = scale_px(16, dpi);
    let anchor_x = (viewport_rect.right() - margin - popup_w).max(viewport_rect.x);
    let target_y = (viewport_rect.bottom() - margin - popup_h).max(viewport_rect.y);
    Rect::new(
        anchor_x,
        target_y - ANCHOR_GAP_LOGICAL - 1,
        popup_w.max(1),
        1,
    )
}

pub fn find_bar_size(dpi_scale: f32) -> (i32, i32) {
    let dpi = safe_dpi(dpi_scale);
    (scale_px(396, dpi), scale_px(40, dpi))
}

pub fn compute_find_bar_controls(
    bar_w: i32,
    bar_h: i32,
    dpi_scale: f32,
) -> (Rect, Rect, Rect, Rect, Rect, Rect) {
    let dpi = safe_dpi(dpi_scale);
    let pad = scale_px(8, dpi);
    let btn_sz = scale_px(24, dpi);
    let btn_gap = scale_px(3, dpi);
    let case_w = scale_px(28, dpi);
    let counter_w = scale_px(44, dpi);
    let y = (bar_h - btn_sz) / 2;
    let close_x = bar_w - pad - btn_sz;
    let next_x = close_x - btn_gap - btn_sz;
    let prev_x = next_x - btn_gap - btn_sz;
    let case_x = prev_x - btn_gap - case_w;
    let counter_x = case_x - btn_gap - counter_w;
    let edit_right = counter_x - scale_px(6, dpi);
    let edit_w = (edit_right - pad).max(48);
    let edit_h = (bar_h - scale_px(12, dpi)).max(18);
    (
        Rect::new(pad, (bar_h - edit_h) / 2, edit_w, edit_h),
        Rect::new(counter_x, y, counter_w, btn_sz),
        Rect::new(case_x, y, case_w, btn_sz),
        Rect::new(prev_x, y, btn_sz, btn_sz),
        Rect::new(next_x, y, btn_sz, btn_sz),
        Rect::new(close_x, y, btn_sz, btn_sz),
    )
}

pub fn compute_find_bar_edit_rect(bar_w: i32, bar_h: i32, dpi_scale: f32) -> Rect {
    compute_find_bar_controls(bar_w, bar_h, dpi_scale).0
}

pub fn compute_find_bar_buttons(bar_w: i32, bar_h: i32, dpi_scale: f32) -> (Rect, Rect, Rect) {
    let (_, _, _, prev_r, next_r, close_r) = compute_find_bar_controls(bar_w, bar_h, dpi_scale);
    (prev_r, next_r, close_r)
}

pub fn compute_palette_edit_rect(width: i32, dpi_scale: f32) -> Rect {
    let dpi = safe_dpi(dpi_scale);
    let pad = scale_px(12, dpi);
    let icon_gap = scale_px(24, dpi);
    let x = pad + icon_gap;
    let w = (width - pad - x).max(60);
    Rect::new(x, scale_px(14, dpi), w, scale_px(26, dpi))
}

pub fn popover_preferred_size(kind: &PopupKind, data: &PopoverData, dpi_scale: f32) -> (i32, i32) {
    let dpi = safe_dpi(dpi_scale);
    let s = |v: i32| scale_px(v, dpi);
    match kind {
        PopupKind::ShieldMenu => (s(276), s(212)),
        PopupKind::RamMenu => (s(272), s(188)),
        PopupKind::MainMenu => {
            let rows = if data.is_private { 9 } else { 12 };
            (s(264), s(16 + rows * 32 + 27))
        }
        PopupKind::SettingsDrawer(_) => (s(SETTINGS_W_LOGICAL), s(SETTINGS_H_LOGICAL)),
        PopupKind::PasswordsPopover => {
            let count = data.matching_passwords.len().min(MAX_MATCHING_PASSWORD_ROWS);
            let body_h = if count == 0 {
                104
            } else {
                (count as i32) * 76 + ((count as i32 - 1).max(0)) * 8
            };
            let h = (66 + body_h + 14).min(460);
            (s(320), s(h))
        }
        PopupKind::BookmarkPopover(model) => {
            let group_count = model.groups.len().clamp(1, MAX_BOOKMARK_GROUPS_VISIBLE) as i32;
            let list_h = group_count * 32 + (group_count - 1).max(0) * 4;
            let h = 12 + 24 + 8 + 44 + 10 + 18 + 4 + list_h + 10 + 1 + 8 + 30 + 12;
            (s(300), s(h))
        }
        PopupKind::DownloadsPopover(model) => {
            let body_h = download_flyout_content_height(&model.items);
            let h = (10 + 28 + 8 + 1 + 8 + body_h + 8 + 1 + 8 + 30 + 12).min(540);
            (s(340), s(h))
        }
        PopupKind::PermissionPopover(model) => {
            let priv_extra = if model.is_private { 22 } else { 0 };
            let btn_count = if model.is_private { 2 } else { 4 };
            let btns_h = btn_count * 32 + (btn_count - 1) * 6;
            let h = 12 + 24 + 10 + 52 + 8 + priv_extra + btns_h + 12;
            (s(320), s(h))
        }
        PopupKind::ScreenshotPreview(_) => (s(312), s(286)),
        PopupKind::LibraryDrawer(_) => (s(364), s(418)),
        PopupKind::Autocomplete => {
            let count = data.autocomplete_items.len().min(MAX_AUTOCOMPLETE_ITEMS);
            let h = if count == 0 { 0 } else { 12 + count * 38 };
            (s(380), s(h as i32))
        }
        PopupKind::CommandPalette => {
            let visible = data.command_palette_items.len().clamp(1, 9) as i32;
            (s(540), s(58 + visible * 42 + 12))
        }
        PopupKind::TabContextMenu(_) => {
            let other_ws = data
                .workspaces
                .iter()
                .filter(|(id, _, _)| *id != data.active_workspace_id)
                .count();
            let ws_section = if other_ws > 0 {
                10 + 18 + other_ws as i32 * 28
            } else {
                0
            };
            (s(252), s(16 + 8 * 30 + ws_section + 20 + 4 * 30 + 8))
        }
        PopupKind::FindBar => find_bar_size(dpi),
    }
}

pub(super) fn build_popover_regions_with_scroll(
    kind: &PopupKind,
    data: &PopoverData,
    width: i32,
    height: i32,
    dpi_scale: f32,
    scroll_offset: i32,
) -> (Vec<HitRegion>, i32, Option<Rect>) {
    let dpi = safe_dpi(dpi_scale);
    let s = |v: i32| scale_px(v, dpi);
    let pad = s(12);
    let inner_w = (width - 2 * pad).max(40);
    let mut regions = Vec::new();
    let mut max_scroll = 0;
    let mut content_clip = None;

    match kind {
        PopupKind::ShieldMenu => {
            let active = data.adblock_enabled && !data.adblock_paused_on_site;
            let y0 = pad;
            let toggle_w = s(50);
            let toggle_h = s(22);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y0, inner_w - toggle_w - s(8), s(24)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "Kalkan ve Gizlilik".to_string(),
                    font_logical: 13,
                    bold: true,
                    mono: false,
                    muted: false,
                    align: TextAlign::Left,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + inner_w - toggle_w, y0 + s(1), toggle_w, toggle_h),
                action: Some(PopupAction::ToggleAdblockGlobal),
                kind: RegionKind::TogglePill {
                    on: data.adblock_enabled,
                },
            });

            let stat_y = y0 + s(34);
            let gap = s(8);
            let stat_w = (inner_w - gap) / 2;
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, stat_y, stat_w, s(50)),
                action: None,
                kind: RegionKind::StatBox {
                    label: "Bu Sekme".to_string(),
                    value: data.current_tab_blocked.to_string(),
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + stat_w + gap, stat_y, inner_w - stat_w - gap, s(50)),
                action: None,
                kind: RegionKind::StatBox {
                    label: "Toplam Oturum".to_string(),
                    value: data.total_blocked.to_string(),
                },
            });

            let dom_y = stat_y + s(60);
            let domain_label = if data.current_domain.is_empty() {
                "Korumalı sistem sayfası".to_string()
            } else {
                data.current_domain.clone()
            };
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, dom_y, inner_w, s(22)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: domain_label,
                    font_logical: 11,
                    bold: true,
                    mono: true,
                    muted: data.current_domain.is_empty(),
                    align: TextAlign::Left,
                },
            });

            let btn_y = dom_y + s(28);
            let has_domain = !data.current_domain.is_empty();
            let btn_label = if !has_domain {
                "Bu sayfa için site ayarı yok"
            } else if data.adblock_paused_on_site {
                "Bu sitede etkinleştir"
            } else {
                "Bu sitede duraklat"
            };
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, btn_y, inner_w, s(32)),
                action: has_domain
                    .then(|| PopupAction::ToggleAdblockSite(data.current_domain.clone())),
                kind: RegionKind::PillButton {
                    label: btn_label.to_string(),
                    active,
                    primary: has_domain && data.adblock_paused_on_site,
                    disabled: !has_domain,
                },
            });

            let hint_y = btn_y + s(40);
            let status_note = if !data.adblock_enabled {
                "Kalkan genel olarak kapalı."
            } else {
                "Google Auth & Flow koruması aktif."
            };
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, hint_y, inner_w, s(18)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: status_note.to_string(),
                    font_logical: 10,
                    bold: false,
                    mono: false,
                    muted: true,
                    align: TextAlign::Left,
                },
            });
        }

        PopupKind::RamMenu => {
            let y0 = pad;
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y0, inner_w - s(76), s(24)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "Bellek Yönetimi".to_string(),
                    font_logical: 13,
                    bold: true,
                    mono: false,
                    muted: false,
                    align: TextAlign::Left,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + inner_w - s(72), y0 + s(1), s(72), s(22)),
                action: None,
                kind: RegionKind::Chip {
                    label: format!("{} MB", data.ram_mb),
                    removable: false,
                },
            });

            let stat_y = y0 + s(34);
            let gap = s(6);
            let col_w = (inner_w - 2 * gap) / 3;
            for (idx, (label, val)) in [
                ("Aktif", data.active_tab_count),
                ("Arka Plan", data.live_bg_tab_count),
                ("Uykuda", data.sleeping_tab_count),
            ]
            .into_iter()
            .enumerate()
            {
                let x = pad + idx as i32 * (col_w + gap);
                regions.push(HitRegion {
                clip: None,
                    rect: Rect::new(x, stat_y, col_w, s(50)),
                    action: None,
                    kind: RegionKind::StatBox {
                        label: label.to_string(),
                        value: val.to_string(),
                    },
                });
            }

            let btn_y = stat_y + s(62);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, btn_y, inner_w, s(34)),
                action: Some(PopupAction::SleepAllInactive),
                kind: RegionKind::PillButton {
                    label: "Tüm Pasif Sekmeleri Uyut".to_string(),
                    active: data.live_bg_tab_count > 0,
                    primary: true,
                    disabled: false,
                },
            });

            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, btn_y + s(42), inner_w, s(22)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "Sabitlenen, ses çalan ve korumalı siteler uyutulmaz.".to_string(),
                    font_logical: 10,
                    bold: false,
                    mono: false,
                    muted: true,
                    align: TextAlign::Left,
                },
            });
        }

        PopupKind::MainMenu => {
            let mut y = s(8);
            let row_h = s(32);
            let push_row = |regions: &mut Vec<HitRegion>,
                            y: &mut i32,
                            icon: IconId,
                            label: &str,
                            shortcut: &str,
                            action: PopupAction| {
                regions.push(HitRegion {
                clip: None,
                    rect: Rect::new(s(8), *y, width - s(16), row_h),
                    action: Some(action),
                    kind: RegionKind::MenuRow {
                        icon,
                        label: label.to_string(),
                        shortcut: shortcut.to_string(),
                        disabled: false,
                        danger: false,
                    },
                });
                *y += row_h;
            };
            let push_divider = |regions: &mut Vec<HitRegion>, y: &mut i32| {
                regions.push(HitRegion {
                clip: None,
                    rect: Rect::new(pad, *y + s(4), inner_w, 1),
                    action: None,
                    kind: RegionKind::Divider,
                });
                *y += s(9);
            };
            push_row(
                &mut regions,
                &mut y,
                IconId::Bolt,
                "Komut Paleti",
                "Ctrl+Shift+P",
                PopupAction::OpenCommandPalette,
            );

            push_divider(&mut regions, &mut y);

            push_row(
                &mut regions,
                &mut y,
                IconId::Pin,
                "Yer İmleri",
                "",
                PopupAction::OpenLibrary(LibraryTab::Bookmarks),
            );
            if !data.is_private {
                push_row(
                    &mut regions,
                    &mut y,
                    IconId::Star,
                    "Yer İmleri Çubuğu",
                    "Ctrl+Shift+B",
                    PopupAction::ToggleShowBookmarksBar,
                );
            }
            push_row(
                &mut regions,
                &mut y,
                IconId::Reload,
                "Geçmiş",
                "Ctrl+H",
                PopupAction::OpenLibrary(LibraryTab::History),
            );
            push_row(
                &mut regions,
                &mut y,
                IconId::Download,
                "İndirmeler",
                "Ctrl+J",
                PopupAction::OpenLibrary(LibraryTab::Downloads),
            );
            if !data.is_private {
                push_row(
                    &mut regions,
                    &mut y,
                    IconId::Key,
                    "Şifre Kasası",
                    "",
                    PopupAction::Navigate(crate::config::PASSWORDS_PAGE_URL.to_string()),
                );
            }

            push_divider(&mut regions, &mut y);

            if !data.is_private {
                let bm_label = if data.is_bookmarked {
                    "Yer İminden Kaldır"
                } else {
                    "Yer İmlerine Ekle"
                };
                push_row(
                    &mut regions,
                    &mut y,
                    IconId::Plus,
                    bm_label,
                    "Ctrl+D",
                    PopupAction::ToggleBookmark,
                );
            }
            let pin_menu_label = if data.focused_tab_pinned {
                "Sabitlemeyi Kaldır"
            } else {
                "Sekmeyi Sabitle"
            };
            push_row(
                &mut regions,
                &mut y,
                IconId::Pin,
                pin_menu_label,
                "Alt+P",
                PopupAction::TogglePinTab(data.focused_tab_id),
            );
            push_row(
                &mut regions,
                &mut y,
                IconId::Camera,
                "Ekran Görüntüsü Al",
                "Ctrl+Shift+X",
                PopupAction::TakeScreenshot,
            );
            push_row(
                &mut regions,
                &mut y,
                IconId::Lock,
                "Yeni Gizli Pencere",
                "Ctrl+Shift+N",
                PopupAction::OpenPrivateWindow,
            );
            push_row(
                &mut regions,
                &mut y,
                IconId::Split,
                "Geliştirici Araçları",
                "F12",
                PopupAction::OpenDevTools,
            );

            push_divider(&mut regions, &mut y);

            push_row(
                &mut regions,
                &mut y,
                IconId::Settings,
                "Ayarlar",
                "Ctrl+,",
                PopupAction::OpenSettings,
            );
        }

        PopupKind::SettingsDrawer(active_cat) => {
            let (settings_regions, settings_max_scroll, settings_clip) =
                super::layout_settings::build_settings_drawer_regions(
                    active_cat,
                    data,
                    width,
                    height,
                    dpi,
                    scroll_offset,
                );
            regions.extend(settings_regions);
            max_scroll = settings_max_scroll;
            content_clip = settings_clip;
        }

        PopupKind::PasswordsPopover => {
            let mut y = s(12);
            let close_sz = s(24);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w - close_sz - s(6), s(22)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "Kayıtlı Şifreler".to_string(),
                    font_logical: 13,
                    bold: true,
                    mono: false,
                    muted: false,
                    align: TextAlign::Left,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + inner_w - close_sz, y, close_sz, close_sz),
                action: Some(PopupAction::Dismiss),
                kind: RegionKind::IconButton {
                    icon: IconId::Close,
                },
            });
            y += s(22);

            let host_text = if data.current_domain.is_empty() {
                "Sistem sayfası".to_string()
            } else {
                data.current_domain.clone()
            };
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, s(18)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: host_text,
                    font_logical: 10,
                    bold: false,
                    mono: !data.current_domain.is_empty(),
                    muted: true,
                    align: TextAlign::Left,
                },
            });
            y += s(22);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += s(10);

            if data.matching_passwords.is_empty() {
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y + s(6), inner_w, s(26)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: "Bu site için kayıtlı şifre yok".to_string(),
                        font_logical: 11,
                        bold: false,
                        mono: false,
                        muted: true,
                        align: TextAlign::Center,
                    },
                });
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y + s(44), inner_w, s(34)),
                    action: (!data.is_private).then_some(PopupAction::ImportPasswordsCsv),
                    kind: RegionKind::PillButton {
                        label: "Google / Chrome CSV İçe Aktar".to_string(),
                        active: false,
                        primary: !data.is_private,
                        disabled: data.is_private,
                    },
                });
            } else {
                let list_clip = Rect::new(0, y, width, (height - y - s(6)).max(1));
                content_clip = Some(list_clip);
                let card_h = s(76);
                let gap = s(8);
                let btn_h = s(26);
                let btn_w = (inner_w - s(24)) / 2;
                let mut list_regions = Vec::new();
                let mut cur_y = y + s(2);
                for item in data.matching_passwords.iter().take(MAX_MATCHING_PASSWORD_ROWS) {
                    let uname = if item.username.trim().is_empty() {
                        "(Kullanıcı adı yok)".to_string()
                    } else {
                        item.username.clone()
                    };
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(pad, cur_y, inner_w, card_h),
                        action: None,
                        kind: RegionKind::PasswordCard {
                            site_name: if item.site_name.trim().is_empty() {
                                item.host.clone()
                            } else {
                                item.site_name.clone()
                            },
                            username: uname,
                        },
                    });
                    let by = cur_y + card_h - btn_h - s(8);
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(pad + s(8), by, btn_w, btn_h),
                        action: Some(PopupAction::AutofillPassword(item.id)),
                        kind: RegionKind::PillButton {
                            label: "Doldur".to_string(),
                            active: true,
                            primary: true,
                            disabled: false,
                        },
                    });
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(pad + s(16) + btn_w, by, inner_w - s(24) - btn_w, btn_h),
                        action: Some(PopupAction::CopyPassword(item.id)),
                        kind: RegionKind::PillButton {
                            label: "Kopyala".to_string(),
                            active: false,
                            primary: false,
                            disabled: false,
                        },
                    });
                    cur_y += card_h + gap;
                }
                let total_h = (cur_y - gap + s(8)) - list_clip.y;
                let calc_max = (total_h - list_clip.h).max(0);
                let clamped = scroll_offset.clamp(0, calc_max);
                for r in &mut list_regions {
                    r.rect.y -= clamped;
                }
                regions.extend(list_regions);
                max_scroll = calc_max;
            }
        }

        PopupKind::BookmarkPopover(model) => {
            let mut y = s(12);
            let close_sz = s(24);
            let heading = if model.just_added {
                "Yer İmi Eklendi"
            } else {
                "Yer İmini Düzenle"
            };
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w - close_sz - s(6), s(24)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: heading.to_string(),
                    font_logical: 13,
                    bold: true,
                    mono: false,
                    muted: false,
                    align: TextAlign::Left,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + inner_w - close_sz, y, close_sz, close_sz),
                action: Some(PopupAction::Dismiss),
                kind: RegionKind::IconButton {
                    icon: IconId::Close,
                },
            });
            y += s(32);

            let card_h = s(44);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, card_h),
                action: None,
                kind: RegionKind::CardBg,
            });
            let bm_title = if model.title.trim().is_empty() {
                if model.domain.is_empty() {
                    model.url.clone()
                } else {
                    model.domain.clone()
                }
            } else {
                model.title.clone()
            };
            let bm_sub = if model.domain.is_empty() {
                model.url.clone()
            } else {
                model.domain.clone()
            };
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + s(10), y + s(5), (inner_w - s(20)).max(20), s(18)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: bm_title,
                    font_logical: 11,
                    bold: true,
                    mono: false,
                    muted: false,
                    align: TextAlign::Left,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + s(10), y + s(23), (inner_w - s(20)).max(20), s(16)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: bm_sub,
                    font_logical: 9,
                    bold: false,
                    mono: true,
                    muted: true,
                    align: TextAlign::Left,
                },
            });
            y += card_h + s(10);

            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, s(18)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "KLASÖR / GRUP".to_string(),
                    font_logical: 9,
                    bold: true,
                    mono: false,
                    muted: true,
                    align: TextAlign::Left,
                },
            });
            y += s(22);

            let footer_h = s(30) + s(12);
            let footer_div_y = height - footer_h - s(8) - 1;
            let list_clip = Rect::new(0, y, width, (footer_div_y - s(10) - y).max(s(32)));
            content_clip = Some(list_clip);

            let groups_owned: Vec<String> = if model.groups.is_empty() {
                vec![crate::storage::DEFAULT_BOOKMARK_GROUP.to_string()]
            } else {
                model.groups.clone()
            };
            let row_h = s(32);
            let row_gap = s(4);
            let mut list_regions = Vec::with_capacity(groups_owned.len());
            let mut cur_y = y;
            for grp in &groups_owned {
                list_regions.push(HitRegion {
                    clip: Some(list_clip),
                    rect: Rect::new(pad, cur_y, inner_w, row_h),
                    action: Some(PopupAction::SetBookmarkGroup {
                        url: model.url.clone(),
                        group_name: grp.clone(),
                    }),
                    kind: RegionKind::CategoryRow {
                        icon: IconId::Star,
                        label: grp.clone(),
                        active: *grp == model.current_group,
                    },
                });
                cur_y += row_h + row_gap;
            }
            let total_h = (cur_y - row_gap) - list_clip.y;
            let calc_max = (total_h - list_clip.h).max(0);
            let clamped = scroll_offset.clamp(0, calc_max);
            for r in &mut list_regions {
                r.rect.y -= clamped;
            }
            regions.extend(list_regions);
            max_scroll = calc_max;

            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, footer_div_y, inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            let btn_y = footer_div_y + 1 + s(8);
            let gap = s(8);
            let rm_w = (inner_w - gap) * 2 / 5;
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, btn_y, rm_w, s(30)),
                action: Some(PopupAction::RemoveBookmarkByUrl(model.url.clone())),
                kind: RegionKind::PillButton {
                    label: "Kaldır".to_string(),
                    active: false,
                    primary: false,
                    disabled: false,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + rm_w + gap, btn_y, inner_w - rm_w - gap, s(30)),
                action: Some(PopupAction::OpenHomeFromBookmark),
                kind: RegionKind::PillButton {
                    label: "Anasayfada Aç".to_string(),
                    active: true,
                    primary: true,
                    disabled: false,
                },
            });
        }

        PopupKind::DownloadsPopover(model) => {
            let mut y = s(10);
            let close_sz = s(24);
            let badge_w = if model.active_count > 0 { s(62) } else { 0 };
            let title_w = (inner_w - close_sz - badge_w - s(12)).max(40);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, title_w, s(28)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "İndirmeler".to_string(),
                    font_logical: 13,
                    bold: true,
                    mono: false,
                    muted: false,
                    align: TextAlign::Left,
                },
            });
            if model.active_count > 0 {
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(
                        pad + inner_w - close_sz - s(6) - badge_w,
                        y + s(4),
                        badge_w,
                        s(20),
                    ),
                    action: None,
                    kind: RegionKind::Chip {
                        label: format!("{} aktif", model.active_count),
                        removable: false,
                    },
                });
            }
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + inner_w - close_sz, y + s(2), close_sz, close_sz),
                action: Some(PopupAction::Dismiss),
                kind: RegionKind::IconButton {
                    icon: IconId::Close,
                },
            });
            y += s(36);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += 1 + s(8);

            let footer_h = s(30) + s(12);
            let footer_div_y = height - footer_h - s(8) - 1;
            let list_clip = Rect::new(0, y, width, (footer_div_y - s(8) - y).max(s(40)));
            content_clip = Some(list_clip);

            if model.items.is_empty() {
                regions.push(HitRegion {
                    clip: Some(list_clip),
                    rect: Rect::new(pad, y + s(24), inner_w, s(24)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: "Henüz indirme yok.".to_string(),
                        font_logical: 11,
                        bold: false,
                        mono: false,
                        muted: true,
                        align: TextAlign::Center,
                    },
                });
            } else {
                let mut list_regions = Vec::new();
                let mut cur_y = y;
                let row_gap = s(6);
                let btn_h = s(24);
                let btn_gap = s(6);
                let card_pad = s(8);
                for item in model.items.iter().take(MAX_DOWNLOAD_FLYOUT_ITEMS) {
                    let is_active = item.status == "in_progress";
                    let is_paused = item.status == "paused";
                    let is_completed = item.status == "completed";
                    let card_h = s(download_item_height_logical(&item.status));
                    let inner_x = pad + card_pad;
                    let card_inner_w = (inner_w - 2 * card_pad).max(20);

                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(pad, cur_y, inner_w, card_h),
                        action: None,
                        kind: RegionKind::CardBg,
                    });
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(inner_x, cur_y + s(5), card_inner_w, s(17)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: if item.filename.trim().is_empty() {
                                "download".to_string()
                            } else {
                                item.filename.clone()
                            },
                            font_logical: 11,
                            bold: true,
                            mono: false,
                            muted: false,
                            align: TextAlign::Left,
                        },
                    });
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(inner_x, cur_y + s(22), card_inner_w, s(15)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: format_download_flyout_subtitle(item),
                            font_logical: 9,
                            bold: false,
                            mono: is_active || is_paused,
                            muted: true,
                            align: TextAlign::Left,
                        },
                    });

                    if is_active || is_paused {
                        list_regions.push(HitRegion {
                            clip: Some(list_clip),
                            rect: Rect::new(inner_x, cur_y + s(40), card_inner_w, s(4).max(3)),
                            action: None,
                            kind: RegionKind::DownloadProgressBar {
                                percent: item.progress_percent,
                                paused: is_paused,
                            },
                        });
                        let by = cur_y + card_h - btn_h - s(6);
                        let half_w = (card_inner_w - btn_gap) / 2;
                        let primary_action = if is_active {
                            PopupAction::DownloadPause {
                                download_id: item.download_id,
                                db_id: item.db_id,
                            }
                        } else {
                            PopupAction::DownloadResume {
                                download_id: item.download_id,
                                db_id: item.db_id,
                            }
                        };
                        let primary_label = if is_active { "Duraklat" } else { "Devam" };
                        list_regions.push(HitRegion {
                            clip: Some(list_clip),
                            rect: Rect::new(inner_x, by, half_w, btn_h),
                            action: Some(primary_action),
                            kind: RegionKind::PillButton {
                                label: primary_label.to_string(),
                                active: false,
                                primary: is_paused,
                                disabled: false,
                            },
                        });
                        list_regions.push(HitRegion {
                            clip: Some(list_clip),
                            rect: Rect::new(
                                inner_x + half_w + btn_gap,
                                by,
                                card_inner_w - half_w - btn_gap,
                                btn_h,
                            ),
                            action: Some(PopupAction::DownloadCancel {
                                download_id: item.download_id,
                                db_id: item.db_id,
                            }),
                            kind: RegionKind::PillButton {
                                label: "İptal".to_string(),
                                active: false,
                                primary: false,
                                disabled: false,
                            },
                        });
                    } else if is_completed {
                        let by = cur_y + card_h - btn_h - s(6);
                        let half_w = (card_inner_w - btn_gap) / 2;
                        let can_open = item.file_exists && !item.dest_path.is_empty();
                        list_regions.push(HitRegion {
                            clip: Some(list_clip),
                            rect: Rect::new(inner_x, by, half_w, btn_h),
                            action: can_open.then(|| PopupAction::DownloadOpen {
                                db_id: item.db_id,
                                dest_path: item.dest_path.clone(),
                            }),
                            kind: RegionKind::PillButton {
                                label: "Aç".to_string(),
                                active: false,
                                primary: can_open,
                                disabled: !can_open,
                            },
                        });
                        let can_reveal = !item.dest_path.is_empty() && item.file_exists;
                        list_regions.push(HitRegion {
                            clip: Some(list_clip),
                            rect: Rect::new(
                                inner_x + half_w + btn_gap,
                                by,
                                card_inner_w - half_w - btn_gap,
                                btn_h,
                            ),
                            action: can_reveal.then(|| PopupAction::DownloadReveal {
                                db_id: item.db_id,
                                dest_path: item.dest_path.clone(),
                            }),
                            kind: RegionKind::PillButton {
                                label: "Klasör".to_string(),
                                active: false,
                                primary: false,
                                disabled: !can_reveal,
                            },
                        });
                    }
                    cur_y += card_h + row_gap;
                }
                let total_h = (cur_y - row_gap) - list_clip.y;
                let calc_max = (total_h - list_clip.h).max(0);
                let clamped = scroll_offset.clamp(0, calc_max);
                for r in &mut list_regions {
                    r.rect.y -= clamped;
                }
                regions.extend(list_regions);
                max_scroll = calc_max;
            }

            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, footer_div_y, inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, footer_div_y + 1 + s(8), inner_w, s(30)),
                action: Some(PopupAction::OpenAllDownloads),
                kind: RegionKind::PillButton {
                    label: "Tüm İndirmeleri Aç".to_string(),
                    active: false,
                    primary: false,
                    disabled: false,
                },
            });
        }

        PopupKind::PermissionPopover(model) => {
            let mut y = s(12);
            let close_sz = s(24);
            let icon_sz = s(20);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y + s(2), icon_sz, icon_sz),
                action: None,
                kind: RegionKind::IconButton {
                    icon: IconId::Shield,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(
                    pad + icon_sz + s(6),
                    y,
                    (inner_w - icon_sz - close_sz - s(12)).max(40),
                    s(24),
                ),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "Site İzni İsteği".to_string(),
                    font_logical: 13,
                    bold: true,
                    mono: false,
                    muted: false,
                    align: TextAlign::Left,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + inner_w - close_sz, y, close_sz, close_sz),
                action: Some(PopupAction::ResolvePermission {
                    request_id: model.request_id,
                    allow: false,
                    remember: false,
                }),
                kind: RegionKind::IconButton {
                    icon: IconId::Close,
                },
            });
            y += s(34);

            let card_h = s(52);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, card_h),
                action: None,
                kind: RegionKind::CardBg,
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + s(10), y + s(7), (inner_w - s(20)).max(20), s(18)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: model.origin.clone(),
                    font_logical: 11,
                    bold: true,
                    mono: true,
                    muted: false,
                    align: TextAlign::Left,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + s(10), y + s(27), (inner_w - s(20)).max(20), s(18)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: format!("{} erişimi istiyor.", model.permission_label),
                    font_logical: 11,
                    bold: false,
                    mono: false,
                    muted: true,
                    align: TextAlign::Left,
                },
            });
            y += card_h + s(8);

            if model.is_private {
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, inner_w, s(18)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: "Gizli pencerede izinler hatırlanmaz.".to_string(),
                        font_logical: 9,
                        bold: false,
                        mono: false,
                        muted: true,
                        align: TextAlign::Left,
                    },
                });
                y += s(22);
            }

            let btn_h = s(32);
            let btn_gap = s(6);
            if !model.is_private {
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, inner_w, btn_h),
                    action: Some(PopupAction::ResolvePermission {
                        request_id: model.request_id,
                        allow: true,
                        remember: true,
                    }),
                    kind: RegionKind::PillButton {
                        label: "Her Zaman İzin Ver".to_string(),
                        active: false,
                        primary: true,
                        disabled: false,
                    },
                });
                y += btn_h + btn_gap;
            }
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, btn_h),
                action: Some(PopupAction::ResolvePermission {
                    request_id: model.request_id,
                    allow: true,
                    remember: false,
                }),
                kind: RegionKind::PillButton {
                    label: "Bu Seferlik İzin Ver".to_string(),
                    active: false,
                    primary: model.is_private,
                    disabled: false,
                },
            });
            y += btn_h + btn_gap;
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, btn_h),
                action: Some(PopupAction::ResolvePermission {
                    request_id: model.request_id,
                    allow: false,
                    remember: false,
                }),
                kind: RegionKind::PillButton {
                    label: "Reddet".to_string(),
                    active: false,
                    primary: false,
                    disabled: false,
                },
            });
            if !model.is_private {
                y += btn_h + btn_gap;
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, inner_w, btn_h),
                    action: Some(PopupAction::ResolvePermission {
                        request_id: model.request_id,
                        allow: false,
                        remember: true,
                    }),
                    kind: RegionKind::PillButton {
                        label: "Her Zaman Reddet".to_string(),
                        active: false,
                        primary: false,
                        disabled: false,
                    },
                });
            }
        }

        PopupKind::ScreenshotPreview(model) => {
            let mut y = s(12);
            let icon_sz = s(18);
            let close_sz = s(24);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y + s(3), icon_sz, icon_sz),
                action: None,
                kind: RegionKind::IconButton {
                    icon: IconId::Camera,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(
                    pad + icon_sz + s(6),
                    y,
                    (inner_w - icon_sz - close_sz - s(12)).max(40),
                    s(24),
                ),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "Ekran Görüntüsü".to_string(),
                    font_logical: 13,
                    bold: true,
                    mono: false,
                    muted: false,
                    align: TextAlign::Left,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + inner_w - close_sz, y, close_sz, close_sz),
                action: Some(PopupAction::Dismiss),
                kind: RegionKind::IconButton {
                    icon: IconId::Close,
                },
            });
            y += s(24) + s(10);

            let thumb_h = s(162);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, thumb_h),
                action: Some(PopupAction::OpenScreenshot(model.path.clone())),
                kind: RegionKind::ImagePreview,
            });
            y += thumb_h + s(8);

            let display_name = if model.filename.trim().is_empty() {
                "ekran-goruntusu.png".to_string()
            } else {
                model.filename.clone()
            };
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, s(18)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: display_name,
                    font_logical: 10,
                    bold: false,
                    mono: true,
                    muted: true,
                    align: TextAlign::Left,
                },
            });
            y += s(18) + s(10);

            let btn_h = s(30);
            let btn_gap = s(6);
            let btn_w = (inner_w - 2 * btn_gap) / 3;
            let last_w = inner_w - 2 * (btn_w + btn_gap);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, btn_w, btn_h),
                action: Some(PopupAction::OpenScreenshot(model.path.clone())),
                kind: RegionKind::PrimaryPill {
                    label: "Aç".to_string(),
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + btn_w + btn_gap, y, btn_w, btn_h),
                action: Some(PopupAction::CopyScreenshotImage(model.path.clone())),
                kind: RegionKind::PillButton {
                    label: "Kopyala".to_string(),
                    active: false,
                    primary: false,
                    disabled: false,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + 2 * (btn_w + btn_gap), y, last_w, btn_h),
                action: Some(PopupAction::RevealScreenshot(model.path.clone())),
                kind: RegionKind::PillButton {
                    label: "Klasör".to_string(),
                    active: false,
                    primary: false,
                    disabled: false,
                },
            });
        }

        PopupKind::LibraryDrawer(active_tab) => {
            let mut y = s(10);
            let close_sz = s(24);
            let tabs_w = inner_w - close_sz - s(6);
            let tab_gap = s(4);
            let tw = (tabs_w - 2 * tab_gap) / 3;
            for (idx, (tab, label)) in [
                (LibraryTab::Bookmarks, "Yer İmleri"),
                (LibraryTab::History, "Geçmiş"),
                (LibraryTab::Downloads, "İndirmeler"),
            ]
            .into_iter()
            .enumerate()
            {
                let x = pad + idx as i32 * (tw + tab_gap);
                regions.push(HitRegion {
                clip: None,
                    rect: Rect::new(x, y, tw, s(26)),
                    action: Some(PopupAction::OpenLibrary(tab)),
                    kind: RegionKind::TabHeader {
                        label: label.to_string(),
                        active: tab == *active_tab,
                    },
                });
            }
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + inner_w - close_sz, y + s(1), close_sz, close_sz),
                action: Some(PopupAction::Dismiss),
                kind: RegionKind::IconButton {
                    icon: IconId::Close,
                },
            });
            y += s(34);

            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += s(6);

            if data.is_private {
                regions.push(HitRegion {
                clip: None,
                    rect: Rect::new(pad, y, inner_w, s(24)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: "Gizli pencerede veriler diske kaydedilmez.".to_string(),
                        font_logical: 10,
                        bold: false,
                        mono: false,
                        muted: true,
                        align: TextAlign::Left,
                    },
                });
                y += s(26);
            }

            let footer_h = s(34);
            let list_bottom = height - footer_h - s(6);
            let row_h = s(40);
            match active_tab {
                LibraryTab::Bookmarks => {
                    if data.bookmarks.is_empty() {
                        regions.push(HitRegion {
                clip: None,
                            rect: Rect::new(pad, y + s(40), inner_w, s(24)),
                            action: None,
                            kind: RegionKind::StaticLabel {
                                text: "Henüz kayıtlı yer imi yok.".to_string(),
                                font_logical: 11,
                                bold: false,
                                mono: false,
                                muted: true,
                                align: TextAlign::Center,
                            },
                        });
                    } else {
                        for bm in data.bookmarks.iter().take(MAX_LIBRARY_ITEMS) {
                            if y + row_h > list_bottom {
                                break;
                            }
                            let rm_sz = s(22);
                            let subtitle = extract_domain(&bm.url).unwrap_or_else(|| bm.url.clone());
                            regions.push(HitRegion {
                clip: None,
                                rect: Rect::new(s(8), y, width - s(16) - rm_sz - s(4), row_h),
                                action: Some(PopupAction::Navigate(bm.url.clone())),
                                kind: RegionKind::ListRow {
                                    icon: IconId::Pin,
                                    title: if bm.title.is_empty() {
                                        subtitle.clone()
                                    } else {
                                        bm.title.clone()
                                    },
                                    subtitle,
                                    badge: None,
                                },
                            });
                            regions.push(HitRegion {
                clip: None,
                                rect: Rect::new(
                                    width - s(8) - rm_sz,
                                    y + (row_h - rm_sz) / 2,
                                    rm_sz,
                                    rm_sz,
                                ),
                                action: Some(PopupAction::RemoveBookmark(bm.url.clone())),
                                kind: RegionKind::IconButton {
                                    icon: IconId::Close,
                                },
                            });
                            y += row_h;
                        }
                    }
                }
                LibraryTab::History => {
                    if data.history.is_empty() {
                        regions.push(HitRegion {
                clip: None,
                            rect: Rect::new(pad, y + s(40), inner_w, s(24)),
                            action: None,
                            kind: RegionKind::StaticLabel {
                                text: "Geçmiş boş.".to_string(),
                                font_logical: 11,
                                bold: false,
                                mono: false,
                                muted: true,
                                align: TextAlign::Center,
                            },
                        });
                    } else {
                        for item in data.history.iter().take(MAX_LIBRARY_ITEMS) {
                            if y + row_h > list_bottom {
                                break;
                            }
                            let subtitle =
                                extract_domain(&item.url).unwrap_or_else(|| item.url.clone());
                            regions.push(HitRegion {
                clip: None,
                                rect: Rect::new(s(8), y, width - s(16), row_h),
                                action: Some(PopupAction::Navigate(item.url.clone())),
                                kind: RegionKind::ListRow {
                                    icon: IconId::Globe,
                                    title: if item.title.is_empty() {
                                        subtitle.clone()
                                    } else {
                                        item.title.clone()
                                    },
                                    subtitle,
                                    badge: (item.visit_count > 1)
                                        .then(|| format!("×{}", item.visit_count)),
                                },
                            });
                            y += row_h;
                        }
                    }
                }
                LibraryTab::Downloads => {
                    if data.downloads.is_empty() {
                        regions.push(HitRegion {
                clip: None,
                            rect: Rect::new(pad, y + s(40), inner_w, s(24)),
                            action: None,
                            kind: RegionKind::StaticLabel {
                                text: "Henüz indirme yok.".to_string(),
                                font_logical: 11,
                                bold: false,
                                mono: false,
                                muted: true,
                                align: TextAlign::Center,
                            },
                        });
                    } else {
                        for dl in data.downloads.iter().take(MAX_LIBRARY_ITEMS) {
                            if y + row_h > list_bottom {
                                break;
                            }
                            let status_tr = match dl.status.as_str() {
                                "in_progress" => "İndiriliyor",
                                "completed" => "Tamamlandı",
                                "interrupted" => "Kesildi",
                                other => other,
                            };
                            regions.push(HitRegion {
                clip: None,
                                rect: Rect::new(s(8), y, width - s(16), row_h),
                                action: Some(PopupAction::OpenDownload(dl.id)),
                                kind: RegionKind::ListRow {
                                    icon: IconId::Download,
                                    title: dl.filename.clone(),
                                    subtitle: dl.dest_path.clone(),
                                    badge: Some(status_tr.to_string()),
                                },
                            });
                            y += row_h;
                        }
                    }
                }
            }
            let (full_label, full_url) = match active_tab {
                LibraryTab::Bookmarks => ("Anasayfa & Yer İmlerini Aç", crate::config::HOME_PAGE_URL),
                LibraryTab::History => ("Tüm Geçmişi Aç", crate::config::HISTORY_PAGE_URL),
                LibraryTab::Downloads => ("Tüm İndirmeleri Aç", crate::config::DOWNLOADS_PAGE_URL),
            };
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, height - footer_h - s(4), inner_w, s(28)),
                action: Some(PopupAction::Navigate(full_url.to_string())),
                kind: RegionKind::PillButton {
                    label: full_label.to_string(),
                    active: false,
                    primary: false,
                    disabled: false,
                },
            });
        }

        PopupKind::Autocomplete => {
            let mut y = s(6);
            let row_h = s(38);
            for item in data.autocomplete_items.iter().take(MAX_AUTOCOMPLETE_ITEMS) {
                let action = match item.tab_id {
                    Some(tid) => PopupAction::SwitchToTab(tid),
                    None => PopupAction::Navigate(item.url.clone()),
                };
                let icon = if item.tab_id.is_some() {
                    IconId::Split
                } else if item.url.starts_with("https://") {
                    IconId::Lock
                } else {
                    IconId::Globe
                };
                regions.push(HitRegion {
                clip: None,
                    rect: Rect::new(s(6), y, width - s(12), row_h),
                    action: Some(action),
                    kind: RegionKind::AutocompleteRow {
                        icon,
                        title: if item.title.is_empty() {
                            item.url.clone()
                        } else {
                            item.title.clone()
                        },
                        url: item.url.clone(),
                        badge: item.kind_label.clone(),
                    },
                });
                y += row_h;
            }
        }

        PopupKind::CommandPalette => {
            let hdr_h = s(52);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(s(10), s(10), width - s(20), s(34)),
                action: None,
                kind: RegionKind::InfoBox {
                    text: String::new(),
                    mono: false,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(s(14), s(15), s(20), s(24)),
                action: None,
                kind: RegionKind::IconButton { icon: IconId::Bolt },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(0, hdr_h, width, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            let list_clip = Rect::new(0, hdr_h + 1, width, (height - hdr_h - 1).max(1));
            content_clip = Some(list_clip);
            let mut y = hdr_h + s(6);
            let row_h = s(42);
            if data.command_palette_items.is_empty() {
                regions.push(HitRegion {
                    clip: Some(list_clip),
                    rect: Rect::new(pad, y + s(4), inner_w, s(32)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: "Eşleşen komut veya sekme bulunamadı.".to_string(),
                        font_logical: 11,
                        bold: false,
                        mono: false,
                        muted: true,
                        align: TextAlign::Center,
                    },
                });
            } else {
                let mut list_regions = Vec::with_capacity(data.command_palette_items.len());
                for item in &data.command_palette_items {
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(s(6), y, width - s(12), row_h),
                        action: Some(item.action.clone()),
                        kind: RegionKind::ListRow {
                            icon: item.icon,
                            title: item.title.clone(),
                            subtitle: item.subtitle.clone(),
                            badge: item.badge.clone(),
                        },
                    });
                    y += row_h;
                }
                let total_h = (y + s(6)) - list_clip.y;
                let calc_max = (total_h - list_clip.h).max(0);
                let clamped = scroll_offset.clamp(0, calc_max);
                for r in &mut list_regions {
                    r.rect.y -= clamped;
                }
                regions.extend(list_regions);
                max_scroll = calc_max;
            }
        }

        PopupKind::TabContextMenu(tab_id) => {
            let tid = *tab_id;
            let mut y = s(8);
            let row_h = s(30);
            let push_ctx = |regions: &mut Vec<HitRegion>,
                            y: &mut i32,
                            icon: IconId,
                            label: &str,
                            shortcut: &str,
                            action: Option<PopupAction>,
                            danger: bool| {
                let disabled = action.is_none();
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(s(6), *y, width - s(12), row_h),
                    action,
                    kind: RegionKind::MenuRow {
                        icon,
                        label: label.to_string(),
                        shortcut: shortcut.to_string(),
                        disabled,
                        danger,
                    },
                });
                *y += row_h;
            };

            let mute_label = if data.target_muted {
                "Sesi Aç"
            } else {
                "Sustur"
            };
            push_ctx(
                &mut regions,
                &mut y,
                if data.target_muted {
                    IconId::Audio
                } else {
                    IconId::Mute
                },
                mute_label,
                if data.target_is_focused { "Alt+M" } else { "" },
                Some(PopupAction::ToggleMuteTab(tid)),
                false,
            );
            push_ctx(
                &mut regions,
                &mut y,
                IconId::Reload,
                "Yenile",
                if data.target_is_focused { "Ctrl+R" } else { "" },
                Some(PopupAction::ReloadTab(tid)),
                false,
            );
            push_ctx(
                &mut regions,
                &mut y,
                IconId::Globe,
                "URL Kopyala",
                "",
                Some(PopupAction::CopyTabUrl(tid)),
                false,
            );
            let bm_label = if data.target_tab_bookmarked {
                "Yer İminden Kaldır"
            } else {
                "Yer İmine Ekle"
            };
            let bm_icon = if data.target_tab_bookmarked {
                IconId::Star
            } else {
                IconId::Plus
            };
            push_ctx(
                &mut regions,
                &mut y,
                bm_icon,
                bm_label,
                if data.target_is_focused { "Ctrl+D" } else { "" },
                (!data.is_private && data.target_tab_bookmarkable)
                    .then_some(PopupAction::BookmarkTab(tid)),
                false,
            );
            push_ctx(
                &mut regions,
                &mut y,
                IconId::Split,
                "Çoğalt",
                "",
                Some(PopupAction::DuplicateTab(tid)),
                false,
            );

            let pin_label = if data.target_tab_pinned {
                "Sabitlemeyi Kaldır"
            } else {
                "Sabitle"
            };
            push_ctx(
                &mut regions,
                &mut y,
                IconId::Pin,
                pin_label,
                "Alt+P",
                Some(PopupAction::TogglePinTab(tid)),
                false,
            );
            push_ctx(
                &mut regions,
                &mut y,
                IconId::Sleep,
                "Şimdi Uyut",
                "",
                data.target_tab_can_sleep
                    .then_some(PopupAction::SleepTabNow(tid)),
                false,
            );
            push_ctx(
                &mut regions,
                &mut y,
                IconId::Split,
                "Yan Yana Aç",
                "",
                data.target_tab_can_split
                    .then_some(PopupAction::OpenTabInSplit(tid)),
                false,
            );

            let others: Vec<&(WorkspaceId, String, String)> = data
                .workspaces
                .iter()
                .filter(|(id, _, _)| *id != data.active_workspace_id)
                .collect();
            if !others.is_empty() {
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y + s(4), inner_w, 1),
                    action: None,
                    kind: RegionKind::Divider,
                });
                y += s(10);
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, inner_w, s(16)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: "ÇALIŞMA ALANINA TAŞI".to_string(),
                        font_logical: 9,
                        bold: true,
                        mono: false,
                        muted: true,
                        align: TextAlign::Left,
                    },
                });
                y += s(18);
                for (ws_id, ws_name, ws_badge) in others {
                    regions.push(HitRegion {
                        clip: None,
                        rect: Rect::new(s(6), y, width - s(12), s(28)),
                        action: Some(PopupAction::MoveTabWorkspace(tid, *ws_id)),
                        kind: RegionKind::WorkspaceMoveRow {
                            badge: ws_badge.clone(),
                            name: ws_name.clone(),
                        },
                    });
                    y += s(28);
                }
            }

            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y + s(4), inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += s(10);

            push_ctx(
                &mut regions,
                &mut y,
                IconId::Close,
                "Sağdakileri Kapat",
                "",
                data.target_has_right_tabs
                    .then_some(PopupAction::CloseTabsToRight(tid)),
                false,
            );
            push_ctx(
                &mut regions,
                &mut y,
                IconId::Close,
                "Diğerlerini Kapat",
                "",
                data.target_has_other_tabs
                    .then_some(PopupAction::CloseOtherTabs(tid)),
                false,
            );
            push_ctx(
                &mut regions,
                &mut y,
                IconId::Reload,
                "Kapatılanı Geri Aç",
                "Ctrl+Shift+T",
                data.can_reopen_closed
                    .then_some(PopupAction::ReopenClosedTab),
                false,
            );

            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y + s(4), inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += s(10);

            push_ctx(
                &mut regions,
                &mut y,
                IconId::Close,
                "Kapat",
                if data.target_is_focused { "Ctrl+W" } else { "" },
                Some(PopupAction::CloseTab(tid)),
                true,
            );
        }

        PopupKind::FindBar => {}
    }

    (regions, max_scroll, content_clip)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn hit_test_region_index_scrolled(
    kind: &PopupKind,
    data: &PopoverData,
    width: i32,
    height: i32,
    dpi_scale: f32,
    scroll_offset: i32,
    x: i32,
    y: i32,
) -> Option<usize> {
    let (regions, _, _) =
        build_popover_regions_with_scroll(kind, data, width, height, dpi_scale, scroll_offset);
    regions
        .iter()
        .enumerate()
        .rev()
        .find(|(_, r)| {
            r.action.is_some()
                && r.clip.is_none_or(|c| c.contains(x, y))
                && r.rect.contains(x, y)
        })
        .map(|(idx, _)| idx)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn hit_test_popover_scrolled(
    kind: &PopupKind,
    data: &PopoverData,
    width: i32,
    height: i32,
    dpi_scale: f32,
    scroll_offset: i32,
    x: i32,
    y: i32,
) -> Option<PopupAction> {
    let (regions, _, _) =
        build_popover_regions_with_scroll(kind, data, width, height, dpi_scale, scroll_offset);
    regions
        .into_iter()
        .rev()
        .find(|r| {
            r.action.is_some()
                && r.clip.is_none_or(|c| c.contains(x, y))
                && r.rect.contains(x, y)
        })
        .and_then(|r| r.action)
}

