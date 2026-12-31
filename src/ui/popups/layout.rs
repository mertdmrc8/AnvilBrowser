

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

pub fn compute_bookmark_edit_rect(width: i32, dpi_scale: f32) -> Rect {
    let dpi = safe_dpi(dpi_scale);
    let pad = scale_px(12, dpi);
    let inner_w = (width - 2 * pad).max(60);
    let inset_x = scale_px(8, dpi);
    Rect::new(
        pad + inset_x,
        scale_px(46, dpi),
        (inner_w - 2 * inset_x).max(40),
        scale_px(22, dpi),
    )
}

pub fn compute_workspace_rename_edit_rect(width: i32, dpi_scale: f32) -> Rect {
    let dpi = safe_dpi(dpi_scale);
    let pad = scale_px(12, dpi);
    let inner_w = (width - 2 * pad).max(60);
    let inset_x = scale_px(8, dpi);
    Rect::new(
        pad + inset_x,
        scale_px(46, dpi),
        (inner_w - 2 * inset_x).max(40),
        scale_px(22, dpi),
    )
}

pub fn popover_preferred_size(kind: &PopupKind, data: &PopoverData, dpi_scale: f32) -> (i32, i32) {
    let dpi = safe_dpi(dpi_scale);
    let s = |v: i32| scale_px(v, dpi);
    match kind {
        PopupKind::ShieldMenu => (s(276), s(212)),
        PopupKind::SiteInfoPopover => {
            let is_web = !data.current_origin.is_empty() && !data.current_domain.is_empty();
            if is_web {
                // Header(30) + TLS card(52) + Perms hdr(20) + 4*30(120) + div(10) + ForceDark(34) + Zoom(28) + div(10) + ClearCookies(32) + pads(38)
                (s(316), s(386))
            } else {
                let zoom_pct = if data.current_zoom_percent == 0 {
                    data.settings.default_zoom_percent
                } else {
                    data.current_zoom_percent
                };
                let extra = if zoom_pct != data.settings.default_zoom_percent {
                    34
                } else {
                    0
                };
                (s(300), s(142 + extra))
            }
        }
        PopupKind::ZoomPopover => (s(224), s(88)),
        PopupKind::RamMenu => {
            let saved_extra = if data.sleeping_tab_count > 0 { 28 } else { 0 };
            let tab_rows = data.ram_tabs.len().min(5) as i32;
            let tabs_extra = if tab_rows > 0 {
                10 + 18 + tab_rows * 42 + 6
            } else {
                26
            };
            let h = (12 + 24 + 18 + 8 + 50 + 10 + saved_extra + 34 + 10 + tabs_extra + 10)
                .min(460);
            (s(328), s(h))
        }
        PopupKind::MainMenu => {
            let rows = if data.is_private { 11 } else { 14 };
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
        PopupKind::SavePasswordPopover(_) => (s(320), s(212)),
        PopupKind::UrlBarContextMenu(_) => {
            // 6 rows * 30 + 1 divider * 9 + 16 pad = 205
            (s(248), s(205))
        }
        PopupKind::BookmarkPopover(model) => {
            let group_count = model.groups.len().clamp(1, MAX_BOOKMARK_GROUPS_VISIBLE) as i32;
            let list_h = group_count * 32 + (group_count - 1).max(0) * 4;
            let folder_bar_extra = if model.creating_folder { 34 } else { 0 };
            let h = 12 + 24 + 6 + 30 + 4 + 16 + folder_bar_extra + 10 + 22 + 4 + list_h + 10 + 1 + 8 + 30 + 12;
            (s(310), s(h.min(470)))
        }
        PopupKind::BookmarkFolderPopover { items, .. } => {
            let visible = items.len().clamp(1, MAX_FOLDER_POPOVER_VISIBLE) as i32;
            let footer_h = if items.len() > 1 { 42 } else { 0 };
            let h = (12 + 24 + 8 + 1 + 6 + visible * 38 + 8 + footer_h + 6).min(440);
            (s(296), s(h))
        }
        PopupKind::BookmarkContextMenu(_) => {
            // 5 rows * 30 + 2 dividers * 9 + 16 pad = 184
            (s(224), s(186))
        }
        PopupKind::DownloadsPopover(model) => {
            let body_h = download_flyout_content_height(&model.items);
            let h = (10 + 28 + 8 + 1 + 8 + body_h + 8 + 1 + 8 + 30 + 12).min(540);
            (s(340), s(h))
        }
        PopupKind::MediaHubPopover => {
            let count = data.media_hub_items.len().min(5) as i32;
            let body_h = if count == 0 {
                56
            } else {
                count * 82 + (count - 1).max(0) * 8
            };
            let h = (12 + 26 + 8 + 1 + 8 + body_h + 12).min(480);
            (s(352), s(h))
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
        PopupKind::TabSwitcher { items, .. } => {
            let count = items.len().clamp(1, 10);
            let cols = count.min(5) as i32;
            let rows = (count.div_ceil(5)).min(2) as i32;
            let card_w = 156;
            let card_h = 122;
            let gap = 10;
            let pad_l = 14;
            let w = pad_l * 2 + cols * card_w + (cols - 1).max(0) * gap;
            let h = pad_l + 28 + 10 + rows * card_h + (rows - 1).max(0) * gap + pad_l;
            (s(w.max(340)), s(h))
        }
        PopupKind::TabSearch { .. } => {
            let open_n = data.tab_search_open.len();
            let closed_n = data.tab_search_closed.len();
            let mut body_h = 0i32;
            if open_n == 0 && closed_n == 0 {
                body_h = 44;
            } else {
                if open_n > 0 {
                    body_h += 22 + (open_n as i32) * 42;
                }
                if closed_n > 0 {
                    if open_n > 0 {
                        body_h += 10;
                    }
                    body_h += 22 + (closed_n as i32) * 40;
                }
            }
            let h = (58 + body_h + 12).clamp(130, 490);
            (s(520), s(h))
        }
        PopupKind::TabContextMenu(_) => {
            let other_ws = data
                .workspaces
                .iter()
                .filter(|(id, _, _)| *id != data.active_workspace_id)
                .count();
            let ws_section = if other_ws > 0 {
                4 + 18 + other_ws as i32 * 28
            } else {
                0
            };
            let detach_section = 10 + 30 + if data.can_merge_to_other_window { 30 } else { 0 };
            let existing_groups = data
                .active_workspace_groups
                .iter()
                .filter(|(gid, _, _)| Some(*gid) != data.target_tab_group_id)
                .take(4)
                .count();
            let group_rows = 1 + usize::from(data.target_tab_group_id.is_some()) + existing_groups;
            let group_section = 10 + group_rows as i32 * 30;
            (
                s(258),
                s((16 + 9 * 30 + group_section + detach_section + ws_section + 20 + 5 * 30 + 8)
                    .min(720)),
            )
        }
        PopupKind::TabGroupContextMenu { renaming, .. } => {
            if *renaming {
                (s(264), s(126))
            } else {
                // Header(24) + div(9) + swatch row(32) + 4 rows(120) + div(9) + danger row(30) + pads(16)
                (s(248), s(240))
            }
        }
        PopupKind::NavHistoryMenu { entries, .. } => {
            let count = entries.len().clamp(1, 12) as i32;
            (s(320), s((12 + 24 + 8 + 1 + 6 + count * 36 + 8).min(460)))
        }
        PopupKind::WorkspaceContextMenu { renaming, .. } => {
            if *renaming {
                (s(264), s(126))
            } else {
                // Header(24) + divider(9) + 3 rows(90) + divider(9) + 1 danger row(30) + pads(16)
                (s(244), s(178))
            }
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

        PopupKind::SiteInfoPopover => {
            let mut y = s(12);
            let close_sz = s(24);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w - close_sz - s(6), s(24)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "Site Bilgisi".to_string(),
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
            y += s(30);

            let is_web = !data.current_origin.is_empty() && !data.current_domain.is_empty();
            let (status_icon, status_title, status_sub) = if !is_web {
                (
                    IconId::Globe,
                    "Anvil Dahili Sayfa",
                    if data.current_url.is_empty() {
                        "about:blank".to_string()
                    } else {
                        data.current_url.clone()
                    },
                )
            } else if data.current_tls_valid == Some(false) {
                (IconId::LockWarn, "Sertifika Hatası", data.current_origin.clone())
            } else if data.current_is_insecure_http
                || data
                    .current_url
                    .get(..7)
                    .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
            {
                (IconId::LockWarn, "HTTP (Şifresiz)", data.current_origin.clone())
            } else {
                (IconId::Lock, "HTTPS Güvenli", data.current_origin.clone())
            };

            let card_h = s(50);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, card_h),
                action: None,
                kind: RegionKind::CardBg,
            });
            let ico_sz = s(22);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + s(8), y + (card_h - ico_sz) / 2, ico_sz, ico_sz),
                action: None,
                kind: RegionKind::IconButton { icon: status_icon },
            });
            let tx = pad + s(34);
            let tw = (pad + inner_w - s(10) - tx).max(20);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(tx, y + s(7), tw, s(18)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: status_title.to_string(),
                    font_logical: 11,
                    bold: true,
                    mono: false,
                    muted: false,
                    align: TextAlign::Left,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(tx, y + s(26), tw, s(16)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: status_sub,
                    font_logical: 9,
                    bold: false,
                    mono: true,
                    muted: true,
                    align: TextAlign::Left,
                },
            });
            y += card_h + s(10);

            let zoom_pct = if data.current_zoom_percent == 0 {
                data.settings.default_zoom_percent
            } else {
                data.current_zoom_percent
            };
            let zoom_is_custom = zoom_pct != data.settings.default_zoom_percent;

            if is_web {
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, inner_w, s(16)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: "SİTE İZİNLERİ".to_string(),
                        font_logical: 9,
                        bold: true,
                        mono: false,
                        muted: true,
                        align: TextAlign::Left,
                    },
                });
                y += s(20);

                let origin_perms = data.settings.site_permissions.get(&data.current_origin);
                let btn_w = s(86);
                let row_h = s(28);
                for (perm_key, perm_label) in [
                    ("camera", "Kamera"),
                    ("microphone", "Mikrofon"),
                    ("geolocation", "Konum"),
                    ("notifications", "Bildirim"),
                ] {
                    let cur = origin_perms.and_then(|m| m.get(perm_key)).copied();
                    let (state_lbl, next_state, is_active) = match cur {
                        None => ("Sor", Some(true), false),
                        Some(true) => ("İzin Ver", Some(false), true),
                        Some(false) => ("Reddet", None, false),
                    };
                    regions.push(HitRegion {
                        clip: None,
                        rect: Rect::new(pad, y, (inner_w - btn_w - s(8)).max(40), row_h),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: perm_label.to_string(),
                            font_logical: 11,
                            bold: false,
                            mono: false,
                            muted: false,
                            align: TextAlign::Left,
                        },
                    });
                    regions.push(HitRegion {
                        clip: None,
                        rect: Rect::new(pad + inner_w - btn_w, y + s(2), btn_w, row_h - s(4)),
                        action: Some(PopupAction::SetSitePermission {
                            origin: data.current_origin.clone(),
                            permission: perm_key.to_string(),
                            state: next_state,
                        }),
                        kind: RegionKind::PillButton {
                            label: state_lbl.to_string(),
                            active: is_active,
                            primary: false,
                            disabled: false,
                        },
                    });
                    y += s(30);
                }

                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y + s(3), inner_w, 1),
                    action: None,
                    kind: RegionKind::Divider,
                });
                y += s(10);

                let dark_on = data.settings.is_force_dark_domain(&data.current_domain);
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, inner_w, s(32)),
                    action: Some(PopupAction::ToggleForceDarkDomain(
                        data.current_domain.clone(),
                    )),
                    kind: RegionKind::ToggleRow {
                        label: "Zorunlu Karanlık Mod".to_string(),
                        on: dark_on,
                    },
                });
                y += s(38);

                let reset_w = if zoom_is_custom { s(68) } else { 0 };
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, (inner_w - reset_w - s(6)).max(40), s(26)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: format!("Yakınlaştırma: %{zoom_pct}"),
                        font_logical: 11,
                        bold: false,
                        mono: false,
                        muted: !zoom_is_custom,
                        align: TextAlign::Left,
                    },
                });
                if zoom_is_custom {
                    regions.push(HitRegion {
                        clip: None,
                        rect: Rect::new(pad + inner_w - reset_w, y + s(1), reset_w, s(24)),
                        action: Some(PopupAction::ZoomReset),
                        kind: RegionKind::PillButton {
                            label: "Sıfırla".to_string(),
                            active: false,
                            primary: true,
                            disabled: false,
                        },
                    });
                }
                y += s(30);

                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y + s(2), inner_w, 1),
                    action: None,
                    kind: RegionKind::Divider,
                });
                y += s(10);

                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, inner_w, s(32)),
                    action: Some(PopupAction::ClearSiteCookies(data.current_domain.clone())),
                    kind: RegionKind::PillButton {
                        label: "Bu sitenin çerezlerini temizle".to_string(),
                        active: false,
                        primary: false,
                        disabled: false,
                    },
                });
            } else {
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, inner_w, s(26)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: "Dahili Anvil sayfası — site izni gerekmez.".to_string(),
                        font_logical: 10,
                        bold: false,
                        mono: false,
                        muted: true,
                        align: TextAlign::Left,
                    },
                });
                if zoom_is_custom {
                    y += s(30);
                    let reset_w = s(68);
                    regions.push(HitRegion {
                        clip: None,
                        rect: Rect::new(pad, y, (inner_w - reset_w - s(6)).max(40), s(26)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: format!("Yakınlaştırma: %{zoom_pct}"),
                            font_logical: 11,
                            bold: false,
                            mono: false,
                            muted: false,
                            align: TextAlign::Left,
                        },
                    });
                    regions.push(HitRegion {
                        clip: None,
                        rect: Rect::new(pad + inner_w - reset_w, y + s(1), reset_w, s(24)),
                        action: Some(PopupAction::ZoomReset),
                        kind: RegionKind::PillButton {
                            label: "Sıfırla".to_string(),
                            active: false,
                            primary: true,
                            disabled: false,
                        },
                    });
                }
            }
        }

        PopupKind::ZoomPopover => {
            let zoom_pct = if data.current_zoom_percent == 0 {
                data.settings.default_zoom_percent
            } else {
                data.current_zoom_percent
            };
            let is_default = zoom_pct == data.settings.default_zoom_percent;
            let row_y = pad;
            let row_h = s(30);
            let step_w = s(30);
            let gap = s(4);
            let pct_w = s(50);
            let reset_gap = s(8);
            let minus_x = pad;
            let pct_x = minus_x + step_w + gap;
            let plus_x = pct_x + pct_w + gap;
            let reset_x = plus_x + step_w + reset_gap;
            let reset_w = (pad + inner_w - reset_x).max(s(48));

            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(minus_x, row_y, step_w, row_h),
                action: (zoom_pct > 25).then_some(PopupAction::ZoomStep(-10)),
                kind: RegionKind::PillButton {
                    label: "-".to_string(),
                    active: false,
                    primary: false,
                    disabled: zoom_pct <= 25,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pct_x, row_y, pct_w, row_h),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: format!("{zoom_pct}%"),
                    font_logical: 12,
                    bold: true,
                    mono: true,
                    muted: false,
                    align: TextAlign::Center,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(plus_x, row_y, step_w, row_h),
                action: (zoom_pct < 500).then_some(PopupAction::ZoomStep(10)),
                kind: RegionKind::PillButton {
                    label: "+".to_string(),
                    active: false,
                    primary: false,
                    disabled: zoom_pct >= 500,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(reset_x, row_y, reset_w, row_h),
                action: (!is_default).then_some(PopupAction::ZoomReset),
                kind: RegionKind::PillButton {
                    label: "Sıfırla".to_string(),
                    active: false,
                    primary: !is_default,
                    disabled: is_default,
                },
            });

            let div_y = row_y + row_h + s(8);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, div_y, inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            let cap_text = if data.is_private {
                "Gizli oturum"
            } else if !data.current_domain.is_empty() {
                "Bu site için kaydedildi"
            } else {
                "Varsayılan yakınlaştırma"
            };
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, div_y + s(7), inner_w, s(18)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: cap_text.to_string(),
                    font_logical: 10,
                    bold: false,
                    mono: false,
                    muted: true,
                    align: TextAlign::Left,
                },
            });
        }

        PopupKind::RamMenu => {
            let mut y = pad;
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w - s(76), s(24)),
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
                rect: Rect::new(pad + inner_w - s(72), y + s(1), s(72), s(22)),
                action: None,
                kind: RegionKind::Chip {
                    label: format!("{} MB", data.ram_mb),
                    removable: false,
                },
            });
            y += s(24);

            let br = data.ram_breakdown;
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, s(18)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: format!(
                        "Ana: {} MB · WebView2: {} MB · {} süreç",
                        br.main_mb, br.webview_mb, br.process_count
                    ),
                    font_logical: 10,
                    bold: false,
                    mono: true,
                    muted: true,
                    align: TextAlign::Left,
                },
            });
            y += s(24);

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
                    rect: Rect::new(x, y, col_w, s(50)),
                    action: None,
                    kind: RegionKind::StatBox {
                        label: label.to_string(),
                        value: val.to_string(),
                    },
                });
            }
            y += s(58);

            if data.sleeping_tab_count > 0 {
                let saved_mb = data.sleeping_tab_count.saturating_mul(65);
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, inner_w, s(22)),
                    action: None,
                    kind: RegionKind::Chip {
                        label: format!("~{saved_mb} MB tasarruf"),
                        removable: false,
                    },
                });
                y += s(28);
            }

            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, s(34)),
                action: Some(PopupAction::SleepAllInactive),
                kind: RegionKind::PillButton {
                    label: "Tüm Pasif Sekmeleri Uyut".to_string(),
                    active: data.live_bg_tab_count > 0,
                    primary: true,
                    disabled: false,
                },
            });
            y += s(42);

            if data.ram_tabs.is_empty() {
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, inner_w, s(22)),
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
            } else {
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, inner_w, 1),
                    action: None,
                    kind: RegionKind::Divider,
                });
                y += s(8);
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, inner_w, s(16)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: "SEKMELER".to_string(),
                        font_logical: 9,
                        bold: true,
                        mono: false,
                        muted: true,
                        align: TextAlign::Left,
                    },
                });
                y += s(18);

                let list_clip = Rect::new(0, y, width, (height - y - s(8)).max(s(40)));
                content_clip = Some(list_clip);
                let row_h = s(38);
                let row_gap = s(4);
                let btn_h = s(24);
                let mut list_regions = Vec::new();
                let mut cur_y = y;

                for entry in data.ram_tabs.iter().take(MAX_RAM_MENU_TABS) {
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(pad, cur_y, inner_w, row_h),
                        action: None,
                        kind: RegionKind::CardBg,
                    });
                    let title_str = if entry.title.trim().is_empty() {
                        if entry.domain.is_empty() {
                            "Sekme"
                        } else {
                            entry.domain.as_str()
                        }
                    } else {
                        entry.title.as_str()
                    };
                    let sub_str = if entry.is_sleeping {
                        if entry.domain.is_empty() {
                            "Uykuda".to_string()
                        } else {
                            format!("{} · Uykuda", entry.domain)
                        }
                    } else if entry.is_protected {
                        if entry.domain.is_empty() {
                            "Korumalı".to_string()
                        } else {
                            format!("{} · Korumalı", entry.domain)
                        }
                    } else if entry.domain.is_empty() {
                        "Arka Plan".to_string()
                    } else {
                        entry.domain.clone()
                    };

                    let right_edge = pad + inner_w - s(6);
                    let by = cur_y + (row_h - btn_h) / 2;
                    let actions_left = if entry.is_sleeping {
                        let wake_w = s(64);
                        let wx = right_edge - wake_w;
                        list_regions.push(HitRegion {
                            clip: Some(list_clip),
                            rect: Rect::new(wx, by, wake_w, btn_h),
                            action: Some(PopupAction::SwitchToTab(entry.id)),
                            kind: RegionKind::PillButton {
                                label: "Uyandır".to_string(),
                                active: false,
                                primary: true,
                                disabled: false,
                            },
                        });
                        wx - s(6)
                    } else {
                        let sleep_w = s(48);
                        let protect_w = if !entry.domain.is_empty()
                            && !entry.is_protected
                            && !data.is_private
                        {
                            s(46)
                        } else {
                            0
                        };
                        let mut cur_right = right_edge;
                        if protect_w > 0 {
                            cur_right -= protect_w;
                            list_regions.push(HitRegion {
                                clip: Some(list_clip),
                                rect: Rect::new(cur_right, by, protect_w, btn_h),
                                action: Some(PopupAction::AddNeverSleepDomain(
                                    entry.domain.clone(),
                                )),
                                kind: RegionKind::PillButton {
                                    label: "Koru".to_string(),
                                    active: false,
                                    primary: false,
                                    disabled: false,
                                },
                            });
                            cur_right -= s(4);
                        }
                        cur_right -= sleep_w;
                        list_regions.push(HitRegion {
                            clip: Some(list_clip),
                            rect: Rect::new(cur_right, by, sleep_w, btn_h),
                            action: (!entry.is_protected)
                                .then_some(PopupAction::SleepTabNow(entry.id)),
                            kind: RegionKind::PillButton {
                                label: "Uyut".to_string(),
                                active: false,
                                primary: false,
                                disabled: entry.is_protected,
                            },
                        });
                        cur_right - s(6)
                    };

                    let tx = pad + s(8);
                    let tw = (actions_left - tx).max(20);
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(tx, cur_y + s(4), tw, s(16)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: title_str.to_string(),
                            font_logical: 10,
                            bold: true,
                            mono: false,
                            muted: entry.is_sleeping,
                            align: TextAlign::Left,
                        },
                    });
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(tx, cur_y + s(20), tw, s(14)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: sub_str,
                            font_logical: 9,
                            bold: false,
                            mono: true,
                            muted: true,
                            align: TextAlign::Left,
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
            }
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
            push_row(
                &mut regions,
                &mut y,
                IconId::Split,
                "Sekmelerde Ara",
                "Ctrl+Shift+A",
                PopupAction::OpenTabSearch,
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
                IconId::Globe,
                "Klavye Kısayolları",
                "Ctrl+/",
                PopupAction::OpenShortcuts,
            );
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
            let heading = if model.creating_folder {
                "Yeni Klasör Oluştur"
            } else if model.just_added {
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
            y += s(30);

            // Native child EDIT sits cleanly inside this input box (`compute_bookmark_edit_rect`).
            let input_h = s(30);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, input_h),
                action: None,
                kind: RegionKind::InfoBox {
                    text: String::new(),
                    mono: false,
                },
            });
            y += input_h + s(4);

            let bm_sub = if model.creating_folder {
                "Klasör adını yazıp Enter veya Ekle'ye basın".to_string()
            } else if model.domain.is_empty() {
                model.url.clone()
            } else {
                model.domain.clone()
            };
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + s(2), y, (inner_w - s(4)).max(20), s(16)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: bm_sub,
                    font_logical: 9,
                    bold: false,
                    mono: !model.creating_folder,
                    muted: true,
                    align: TextAlign::Left,
                },
            });
            y += s(18);

            if model.creating_folder {
                let gap = s(6);
                let add_w = (inner_w - gap) / 2;
                let can_add = !model.new_folder_name.trim().is_empty();
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y + s(2), add_w, s(26)),
                    action: can_add.then(|| {
                        PopupAction::BookmarkCreateFolder(model.new_folder_name.clone())
                    }),
                    kind: RegionKind::PillButton {
                        label: "Klasör Ekle".to_string(),
                        active: false,
                        primary: can_add,
                        disabled: !can_add,
                    },
                });
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad + add_w + gap, y + s(2), inner_w - add_w - gap, s(26)),
                    action: Some(PopupAction::BookmarkToggleNewFolder(false)),
                    kind: RegionKind::PillButton {
                        label: "Vazgeç".to_string(),
                        active: false,
                        primary: false,
                        disabled: false,
                    },
                });
                y += s(34);
            }

            y += s(8);
            let new_btn_w = s(96);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, (inner_w - new_btn_w - s(6)).max(40), s(22)),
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
            if !model.creating_folder {
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad + inner_w - new_btn_w, y, new_btn_w, s(22)),
                    action: Some(PopupAction::BookmarkToggleNewFolder(true)),
                    kind: RegionKind::PillButton {
                        label: "+ Yeni Klasör".to_string(),
                        active: false,
                        primary: false,
                        disabled: false,
                    },
                });
            }
            y += s(26);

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
                        icon: if grp == crate::storage::DEFAULT_BOOKMARK_GROUP {
                            IconId::Star
                        } else {
                            IconId::Folder
                        },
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
            let gap = s(6);
            let rm_w = s(68);
            let home_w = s(84);
            let save_w = (inner_w - rm_w - home_w - 2 * gap).max(s(64));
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
                rect: Rect::new(pad + rm_w + gap, btn_y, home_w, s(30)),
                action: Some(PopupAction::OpenHomeFromBookmark),
                kind: RegionKind::PillButton {
                    label: "Anasayfa".to_string(),
                    active: false,
                    primary: false,
                    disabled: false,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + rm_w + home_w + 2 * gap, btn_y, save_w, s(30)),
                action: Some(PopupAction::UpdateBookmarkMeta {
                    url: model.url.clone(),
                    title: model.title.clone(),
                    group_name: model.current_group.clone(),
                }),
                kind: RegionKind::PrimaryPill {
                    label: "Kaydet".to_string(),
                },
            });
        }

        PopupKind::BookmarkFolderPopover { title, items } => {
            let mut y = s(12);
            let close_sz = s(24);
            let ico_sz = s(18);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y + s(3), ico_sz, ico_sz),
                action: None,
                kind: RegionKind::IconButton {
                    icon: IconId::Folder,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(
                    pad + ico_sz + s(6),
                    y,
                    (inner_w - ico_sz - close_sz - s(12)).max(40),
                    s(24),
                ),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: title.clone(),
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
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += 1 + s(6);

            let has_footer = items.len() > 1;
            let footer_h = if has_footer { s(42) } else { s(6) };
            let list_clip = Rect::new(0, y, width, (height - y - footer_h).max(s(38)));
            content_clip = Some(list_clip);

            if items.is_empty() {
                regions.push(HitRegion {
                    clip: Some(list_clip),
                    rect: Rect::new(pad, y + s(6), inner_w, s(26)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: "Bu klasörde yer imi yok.".to_string(),
                        font_logical: 11,
                        bold: false,
                        mono: false,
                        muted: true,
                        align: TextAlign::Center,
                    },
                });
            } else {
                let row_h = s(38);
                let mut list_regions = Vec::with_capacity(items.len());
                let mut cur_y = y;
                for bm in items {
                    let dom = extract_domain(&bm.url).unwrap_or_else(|| bm.url.clone());
                    let display_title = if bm.title.trim().is_empty() {
                        dom.clone()
                    } else {
                        bm.title.clone()
                    };
                    let badge = if bm.group_name != *title
                        && bm.group_name != crate::storage::DEFAULT_BOOKMARK_GROUP
                        && !bm.group_name.trim().is_empty()
                    {
                        Some(bm.group_name.clone())
                    } else {
                        None
                    };
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(s(6), cur_y, width - s(12), row_h),
                        action: Some(PopupAction::Navigate(bm.url.clone())),
                        kind: RegionKind::ListRow {
                            icon: IconId::Star,
                            title: display_title,
                            subtitle: dom,
                            badge,
                        },
                    });
                    cur_y += row_h;
                }
                let total_h = (cur_y + s(4)) - list_clip.y;
                let calc_max = (total_h - list_clip.h).max(0);
                let clamped = scroll_offset.clamp(0, calc_max);
                for r in &mut list_regions {
                    r.rect.y -= clamped;
                }
                regions.extend(list_regions);
                max_scroll = calc_max;
            }

            if has_footer {
                let div_y = height - footer_h;
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, div_y, inner_w, 1),
                    action: None,
                    kind: RegionKind::Divider,
                });
                let urls: Vec<String> = items.iter().map(|b| b.url.clone()).collect();
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, div_y + s(6), inner_w, s(28)),
                    action: Some(PopupAction::OpenBookmarksInNewTabs(urls)),
                    kind: RegionKind::PillButton {
                        label: "Tümünü Yeni Sekmelerde Aç".to_string(),
                        active: false,
                        primary: false,
                        disabled: false,
                    },
                });
            }
        }

        PopupKind::BookmarkContextMenu(bm) => {
            let mut y = s(8);
            let row_h = s(30);
            let push_bm_row = |regions: &mut Vec<HitRegion>,
                               y: &mut i32,
                               icon: IconId,
                               label: &str,
                               action: PopupAction,
                               danger: bool| {
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(s(6), *y, width - s(12), row_h),
                    action: Some(action),
                    kind: RegionKind::MenuRow {
                        icon,
                        label: label.to_string(),
                        shortcut: String::new(),
                        disabled: false,
                        danger,
                    },
                });
                *y += row_h;
            };
            push_bm_row(
                &mut regions,
                &mut y,
                IconId::Plus,
                "Yeni Sekmede Aç",
                PopupAction::OpenBookmarkInNewTab(bm.url.clone()),
                false,
            );
            push_bm_row(
                &mut regions,
                &mut y,
                IconId::Split,
                "Yan Yana Aç",
                PopupAction::OpenBookmarkInSplit(bm.url.clone()),
                false,
            );
            push_bm_row(
                &mut regions,
                &mut y,
                IconId::Globe,
                "Adresi Kopyala",
                PopupAction::CopyText(bm.url.clone()),
                false,
            );
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y + s(4), inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += s(9);
            push_bm_row(
                &mut regions,
                &mut y,
                IconId::Star,
                "Düzenle...",
                PopupAction::EditBookmark(bm.clone()),
                false,
            );
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y + s(4), inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += s(9);
            push_bm_row(
                &mut regions,
                &mut y,
                IconId::Close,
                "Kaldır",
                PopupAction::RemoveBookmarkByUrl(bm.url.clone()),
                true,
            );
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
            let list_clip = Rect::new(0, y, width, (list_bottom - y).max(s(40)));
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
                        content_clip = Some(list_clip);
                        let item_count = data.bookmarks.len().min(MAX_LIBRARY_ITEMS);
                        let total_h = item_count as i32 * row_h;
                        let calc_max = (total_h - list_clip.h).max(0);
                        let clamped = scroll_offset.clamp(0, calc_max);
                        let right_pad = if calc_max > 0 { s(14) } else { s(8) };
                        let mut cur_y = list_clip.y - clamped;
                        let rm_sz = s(22);
                        for bm in data.bookmarks.iter().take(MAX_LIBRARY_ITEMS) {
                            let subtitle =
                                extract_domain(&bm.url).unwrap_or_else(|| bm.url.clone());
                            regions.push(HitRegion {
                                clip: Some(list_clip),
                                rect: Rect::new(
                                    s(8),
                                    cur_y,
                                    (width - s(8) - right_pad - rm_sz - s(4)).max(s(40)),
                                    row_h,
                                ),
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
                                clip: Some(list_clip),
                                rect: Rect::new(
                                    width - right_pad - rm_sz,
                                    cur_y + (row_h - rm_sz) / 2,
                                    rm_sz,
                                    rm_sz,
                                ),
                                action: Some(PopupAction::RemoveBookmark(bm.url.clone())),
                                kind: RegionKind::IconButton {
                                    icon: IconId::Close,
                                },
                            });
                            cur_y += row_h;
                        }
                        max_scroll = calc_max;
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
                        content_clip = Some(list_clip);
                        let item_count = data.history.len().min(MAX_LIBRARY_ITEMS);
                        let total_h = item_count as i32 * row_h;
                        let calc_max = (total_h - list_clip.h).max(0);
                        let clamped = scroll_offset.clamp(0, calc_max);
                        let right_pad = if calc_max > 0 { s(14) } else { s(8) };
                        let mut cur_y = list_clip.y - clamped;
                        for item in data.history.iter().take(MAX_LIBRARY_ITEMS) {
                            let subtitle =
                                extract_domain(&item.url).unwrap_or_else(|| item.url.clone());
                            regions.push(HitRegion {
                                clip: Some(list_clip),
                                rect: Rect::new(
                                    s(8),
                                    cur_y,
                                    (width - s(8) - right_pad).max(s(40)),
                                    row_h,
                                ),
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
                            cur_y += row_h;
                        }
                        max_scroll = calc_max;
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
                        content_clip = Some(list_clip);
                        let item_count = data.downloads.len().min(MAX_LIBRARY_ITEMS);
                        let total_h = item_count as i32 * row_h;
                        let calc_max = (total_h - list_clip.h).max(0);
                        let clamped = scroll_offset.clamp(0, calc_max);
                        let right_pad = if calc_max > 0 { s(14) } else { s(8) };
                        let mut cur_y = list_clip.y - clamped;
                        for dl in data.downloads.iter().take(MAX_LIBRARY_ITEMS) {
                            let status_tr = match dl.status.as_str() {
                                "in_progress" => "İndiriliyor",
                                "completed" => "Tamamlandı",
                                "interrupted" => "Kesildi",
                                other => other,
                            };
                            regions.push(HitRegion {
                                clip: Some(list_clip),
                                rect: Rect::new(
                                    s(8),
                                    cur_y,
                                    (width - s(8) - right_pad).max(s(40)),
                                    row_h,
                                ),
                                action: Some(PopupAction::OpenDownload(dl.id)),
                                kind: RegionKind::ListRow {
                                    icon: IconId::Download,
                                    title: dl.filename.clone(),
                                    subtitle: dl.dest_path.clone(),
                                    badge: Some(status_tr.to_string()),
                                },
                            });
                            cur_y += row_h;
                        }
                        max_scroll = calc_max;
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
                let action = item.custom_action.clone().unwrap_or_else(|| match item.tab_id {
                    Some(tid) => PopupAction::SwitchToTab(tid),
                    None => PopupAction::Navigate(item.url.clone()),
                });
                let icon = if item.kind_label == "Hesapla" || item.kind_label == "Kısayol" {
                    IconId::Bolt
                } else if item.kind_label == "Öneri" {
                    IconId::Globe
                } else if item.tab_id.is_some() {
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

        PopupKind::TabSwitcher { items, selected } => {
            let pad_x = s(14);
            let hdr_y = s(12);
            let title_w = (width - 2 * pad_x) / 2;
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad_x, hdr_y, title_w, s(22)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "Sekme Değiştir".to_string(),
                    font_logical: 12,
                    bold: true,
                    mono: false,
                    muted: false,
                    align: TextAlign::Left,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad_x + title_w, hdr_y, width - 2 * pad_x - title_w, s(22)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "Ctrl bırakınca geçer · Esc iptal".to_string(),
                    font_logical: 9,
                    bold: false,
                    mono: false,
                    muted: true,
                    align: TextAlign::Right,
                },
            });

            if !items.is_empty() {
                let sel = (*selected).min(items.len() - 1);
                // Show a 10-card window keeping `sel` visible even when > 10 tabs are open.
                let window_cap = 10usize;
                let start = if items.len() <= window_cap {
                    0
                } else {
                    sel.saturating_sub(window_cap / 2)
                        .min(items.len() - window_cap)
                };
                let slice = &items[start..(start + window_cap).min(items.len())];
                let cols = slice.len().clamp(1, 5);
                let card_w = s(156);
                let card_h = s(122);
                let gap = s(10);
                let start_y = hdr_y + s(32);

                for (local_i, entry) in slice.iter().enumerate() {
                    let abs_i = start + local_i;
                    let row = local_i / cols;
                    let col = local_i % cols;
                    let cx = pad_x + (col as i32) * (card_w + gap);
                    let cy = start_y + (row as i32) * (card_h + gap);
                    regions.push(HitRegion {
                        clip: None,
                        rect: Rect::new(cx, cy, card_w, card_h),
                        action: Some(PopupAction::SwitchToTab(entry.tab_id)),
                        kind: RegionKind::TabSwitcherCard {
                            title: entry.title.clone(),
                            domain: entry.domain.clone(),
                            is_sleeping: entry.is_sleeping,
                            playing_audio: entry.playing_audio,
                            muted: entry.muted,
                            preview_path: entry.preview_path.clone(),
                            is_selected: abs_i == sel,
                        },
                    });
                }
            }
        }

        PopupKind::TabSearch { .. } => {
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
                kind: RegionKind::IconButton { icon: IconId::Split },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(0, hdr_h, width, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            let list_clip = Rect::new(0, hdr_h + 1, width, (height - hdr_h - 1).max(1));
            content_clip = Some(list_clip);

            let mut cur_y = hdr_h + s(6);
            let mut list_regions = Vec::new();
            if data.tab_search_open.is_empty() && data.tab_search_closed.is_empty() {
                list_regions.push(HitRegion {
                    clip: Some(list_clip),
                    rect: Rect::new(pad, cur_y + s(4), inner_w, s(32)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: "Eşleşen açık veya kapatılan sekme bulunamadı.".to_string(),
                        font_logical: 11,
                        bold: false,
                        mono: false,
                        muted: true,
                        align: TextAlign::Center,
                    },
                });
            } else {
                if !data.tab_search_open.is_empty() {
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(pad, cur_y, inner_w, s(18)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: format!("AÇIK SEKMELER ({})", data.tab_search_open.len()),
                            font_logical: 9,
                            bold: true,
                            mono: false,
                            muted: true,
                            align: TextAlign::Left,
                        },
                    });
                    cur_y += s(22);
                    let row_h = s(42);
                    let close_sz = s(24);
                    let close_x = width - s(10) - close_sz;
                    let row_w = (close_x - s(10)).max(80);
                    for entry in &data.tab_search_open {
                        let icon = if entry.muted {
                            IconId::Mute
                        } else if entry.playing_audio {
                            IconId::Audio
                        } else if entry.is_sleeping {
                            IconId::Sleep
                        } else {
                            IconId::Globe
                        };
                        let mut status_parts = Vec::new();
                        if entry.playing_audio && !entry.muted {
                            status_parts.push("Ses");
                        } else if entry.muted {
                            status_parts.push("Sessiz");
                        }
                        if entry.is_sleeping {
                            status_parts.push("Uykuda");
                        }
                        let sub = if status_parts.is_empty() {
                            if entry.domain.is_empty() {
                                entry.url.clone()
                            } else {
                                entry.domain.clone()
                            }
                        } else {
                            format!(
                                "{} · {}",
                                status_parts.join(" · "),
                                if entry.domain.is_empty() {
                                    entry.url.as_str()
                                } else {
                                    entry.domain.as_str()
                                }
                            )
                        };
                        list_regions.push(HitRegion {
                            clip: Some(list_clip),
                            rect: Rect::new(s(6), cur_y, row_w, row_h),
                            action: Some(PopupAction::FocusMediaTab(
                                entry.workspace_id,
                                entry.tab_id,
                            )),
                            kind: RegionKind::ListRow {
                                icon,
                                title: if entry.title.trim().is_empty() {
                                    entry.url.clone()
                                } else {
                                    entry.title.clone()
                                },
                                subtitle: sub,
                                badge: Some(entry.workspace_name.clone()),
                            },
                        });
                        list_regions.push(HitRegion {
                            clip: Some(list_clip),
                            rect: Rect::new(
                                close_x,
                                cur_y + (row_h - close_sz) / 2,
                                close_sz,
                                close_sz,
                            ),
                            action: Some(PopupAction::CloseTabFromSearch(entry.tab_id)),
                            kind: RegionKind::IconButton {
                                icon: IconId::Close,
                            },
                        });
                        cur_y += row_h;
                    }
                }

                if !data.tab_search_closed.is_empty() {
                    if !data.tab_search_open.is_empty() {
                        list_regions.push(HitRegion {
                            clip: Some(list_clip),
                            rect: Rect::new(pad, cur_y + s(4), inner_w, 1),
                            action: None,
                            kind: RegionKind::Divider,
                        });
                        cur_y += s(10);
                    }
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(pad, cur_y, inner_w, s(18)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: format!(
                                "SON KAPATILANLAR ({})",
                                data.tab_search_closed.len()
                            ),
                            font_logical: 9,
                            bold: true,
                            mono: false,
                            muted: true,
                            align: TextAlign::Left,
                        },
                    });
                    cur_y += s(22);
                    let row_h = s(40);
                    for entry in &data.tab_search_closed {
                        list_regions.push(HitRegion {
                            clip: Some(list_clip),
                            rect: Rect::new(s(6), cur_y, width - s(12), row_h),
                            action: Some(PopupAction::ReopenClosedTabAt(entry.closed_index)),
                            kind: RegionKind::ListRow {
                                icon: IconId::Reload,
                                title: if entry.title.trim().is_empty() {
                                    entry.url.clone()
                                } else {
                                    entry.title.clone()
                                },
                                subtitle: if entry.domain.is_empty() {
                                    entry.url.clone()
                                } else {
                                    entry.domain.clone()
                                },
                                badge: Some("Geri Aç".to_string()),
                            },
                        });
                        cur_y += row_h;
                    }
                }
            }
            let total_h = (cur_y + s(6)) - list_clip.y;
            let calc_max = (total_h - list_clip.h).max(0);
            let clamped = scroll_offset.clamp(0, calc_max);
            for r in &mut list_regions {
                r.rect.y -= clamped;
            }
            regions.extend(list_regions);
            max_scroll = calc_max;
        }

        PopupKind::MediaHubPopover => {
            let mut y = s(12);
            let close_sz = s(24);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, (inner_w - close_sz - s(6)).max(40), s(24)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "Medya Merkezi".to_string(),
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
            y += s(30);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += 1 + s(8);

            let list_clip = Rect::new(0, y, width, (height - y - s(8)).max(s(40)));
            content_clip = Some(list_clip);

            let mut list_regions = Vec::new();
            let mut cur_y = y;
            if data.media_hub_items.is_empty() {
                list_regions.push(HitRegion {
                    clip: Some(list_clip),
                    rect: Rect::new(pad, cur_y + s(8), inner_w, s(32)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: "Ses çalan veya susturulmuş sekme yok.".to_string(),
                        font_logical: 11,
                        bold: false,
                        mono: false,
                        muted: true,
                        align: TextAlign::Center,
                    },
                });
                cur_y += s(48);
            } else {
                let card_h = s(82);
                let card_gap = s(8);
                for entry in &data.media_hub_items {
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(pad, cur_y, inner_w, card_h),
                        action: None,
                        kind: RegionKind::CardBg,
                    });
                    // Top clickable row focuses the tab & switches workspace if needed.
                    let top_h = s(40);
                    let sub = format!(
                        "{} · {}",
                        entry.workspace_name,
                        if entry.domain.is_empty() {
                            "sekme"
                        } else {
                            entry.domain.as_str()
                        }
                    );
                    let badge = if entry.muted {
                        "Susturuldu"
                    } else {
                        "Çalıyor"
                    };
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(pad + s(2), cur_y + s(2), inner_w - s(4), top_h),
                        action: Some(PopupAction::FocusMediaTab(
                            entry.workspace_id,
                            entry.tab_id,
                        )),
                        kind: RegionKind::ListRow {
                            icon: if entry.muted {
                                IconId::Mute
                            } else {
                                IconId::MediaHub
                            },
                            title: if entry.title.trim().is_empty() {
                                "Medya Sekmesi".to_string()
                            } else {
                                entry.title.clone()
                            },
                            subtitle: sub,
                            badge: Some(badge.to_string()),
                        },
                    });

                    // Bottom 1-click action strip: [Git] [Sustur/Aç] [Oynat/Duraklat] [PiP]
                    let btn_y = cur_y + top_h + s(6);
                    let btn_h = s(26);
                    let btn_gap = s(6);
                    let inner_x = pad + s(8);
                    let inner_span = (inner_w - s(16)).max(120);
                    let w_go = s(42);
                    let w_pip = s(44);
                    let rem = (inner_span - w_go - w_pip - 3 * btn_gap).max(80);
                    let w_mute = rem / 2;
                    let w_play = rem - w_mute;

                    let mut bx = inner_x;
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(bx, btn_y, w_go, btn_h),
                        action: Some(PopupAction::FocusMediaTab(
                            entry.workspace_id,
                            entry.tab_id,
                        )),
                        kind: RegionKind::PillButton {
                            label: "Git".to_string(),
                            active: false,
                            primary: false,
                            disabled: false,
                        },
                    });
                    bx += w_go + btn_gap;
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(bx, btn_y, w_mute, btn_h),
                        action: Some(PopupAction::ToggleMuteTab(entry.tab_id)),
                        kind: RegionKind::PillButton {
                            label: if entry.muted { "Sesi Aç" } else { "Sustur" }.to_string(),
                            active: entry.muted,
                            primary: false,
                            disabled: false,
                        },
                    });
                    bx += w_mute + btn_gap;
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(bx, btn_y, w_play, btn_h),
                        action: Some(PopupAction::ToggleMediaPlayback(entry.tab_id)),
                        kind: RegionKind::PillButton {
                            label: if entry.playing_audio {
                                "Duraklat"
                            } else {
                                "Oynat"
                            }
                            .to_string(),
                            active: false,
                            primary: false,
                            disabled: false,
                        },
                    });
                    bx += w_play + btn_gap;
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
                        rect: Rect::new(bx, btn_y, w_pip, btn_h),
                        action: Some(PopupAction::RequestMediaPip(entry.tab_id)),
                        kind: RegionKind::PillButton {
                            label: "PiP".to_string(),
                            active: false,
                            primary: true,
                            disabled: false,
                        },
                    });

                    cur_y += card_h + card_gap;
                }
            }
            let total_h = (cur_y + s(4)) - list_clip.y;
            let calc_max = (total_h - list_clip.h).max(0);
            let clamped = scroll_offset.clamp(0, calc_max);
            for r in &mut list_regions {
                r.rect.y -= clamped;
            }
            regions.extend(list_regions);
            max_scroll = calc_max;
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
            let list_clip = Rect::new(0, s(6), width, (height - s(12)).max(s(30)));
            content_clip = Some(list_clip);
            let mut list_regions = Vec::new();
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
                    clip: Some(list_clip),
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
                &mut list_regions,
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
                &mut list_regions,
                &mut y,
                IconId::Reload,
                "Yenile",
                if data.target_is_focused { "Ctrl+R" } else { "" },
                Some(PopupAction::ReloadTab(tid)),
                false,
            );
            push_ctx(
                &mut list_regions,
                &mut y,
                IconId::Globe,
                "URL Kopyala",
                "",
                Some(PopupAction::CopyTabUrl(tid)),
                false,
            );
            push_ctx(
                &mut list_regions,
                &mut y,
                IconId::Shield,
                "Temiz URL Kopyala",
                if data.target_is_focused { "Ctrl+Shift+C" } else { "" },
                Some(PopupAction::CopyCleanTabUrl(tid)),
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
                &mut list_regions,
                &mut y,
                bm_icon,
                bm_label,
                if data.target_is_focused { "Ctrl+D" } else { "" },
                (!data.is_private && data.target_tab_bookmarkable)
                    .then_some(PopupAction::BookmarkTab(tid)),
                false,
            );
            push_ctx(
                &mut list_regions,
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
                &mut list_regions,
                &mut y,
                IconId::Pin,
                pin_label,
                if data.target_is_focused { "Alt+P" } else { "" },
                Some(PopupAction::TogglePinTab(tid)),
                false,
            );
            push_ctx(
                &mut list_regions,
                &mut y,
                IconId::Sleep,
                "Şimdi Uyut",
                "",
                data.target_tab_can_sleep
                    .then_some(PopupAction::SleepTabNow(tid)),
                false,
            );
            push_ctx(
                &mut list_regions,
                &mut y,
                IconId::Split,
                "Yan Yana Aç",
                "",
                data.target_tab_can_split
                    .then_some(PopupAction::OpenTabInSplit(tid)),
                false,
            );

            // Tab Group actions.
            list_regions.push(HitRegion {
                clip: Some(list_clip),
                rect: Rect::new(pad, y + s(4), inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += s(10);
            push_ctx(
                &mut list_regions,
                &mut y,
                IconId::Folder,
                "Yeni Gruba Ekle",
                "",
                (!data.target_tab_pinned).then_some(PopupAction::AddTabToNewGroup(tid)),
                false,
            );
            if data.target_tab_group_id.is_some() {
                push_ctx(
                    &mut list_regions,
                    &mut y,
                    IconId::Close,
                    "Gruptan Çıkar",
                    "",
                    Some(PopupAction::SetTabGroup(tid, None)),
                    false,
                );
            }
            for (gid, gname, _) in data
                .active_workspace_groups
                .iter()
                .filter(|(gid, _, _)| Some(*gid) != data.target_tab_group_id)
                .take(4)
            {
                let lbl = format!("Gruba Ekle: {gname}");
                push_ctx(
                    &mut list_regions,
                    &mut y,
                    IconId::Folder,
                    &lbl,
                    "",
                    (!data.target_tab_pinned).then_some(PopupAction::SetTabGroup(tid, Some(*gid))),
                    false,
                );
            }

            list_regions.push(HitRegion {
                clip: Some(list_clip),
                rect: Rect::new(pad, y + s(4), inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += s(10);
            push_ctx(
                &mut list_regions,
                &mut y,
                IconId::WinRestore,
                "Yeni Pencereye Taşı",
                "",
                data.can_detach_to_window
                    .then_some(PopupAction::MoveTabToNewWindow(tid)),
                false,
            );
            if data.can_merge_to_other_window {
                push_ctx(
                    &mut list_regions,
                    &mut y,
                    IconId::WinRestore,
                    "Diğer Pencereye Birleştir",
                    "",
                    Some(PopupAction::MergeTabToOtherWindow(tid)),
                    false,
                );
            }

            let others: Vec<&(WorkspaceId, String, String)> = data
                .workspaces
                .iter()
                .filter(|(id, _, _)| *id != data.active_workspace_id)
                .collect();
            if !others.is_empty() {
                y += s(4);
                list_regions.push(HitRegion {
                    clip: Some(list_clip),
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
                    list_regions.push(HitRegion {
                        clip: Some(list_clip),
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

            list_regions.push(HitRegion {
                clip: Some(list_clip),
                rect: Rect::new(pad, y + s(4), inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += s(10);

            let close_after_label = if data.settings.tab_bar_position == TabBarPosition::Left {
                "Alttakileri Kapat"
            } else {
                "Sağdakileri Kapat"
            };
            push_ctx(
                &mut list_regions,
                &mut y,
                IconId::Close,
                close_after_label,
                "",
                data.target_has_right_tabs
                    .then_some(PopupAction::CloseTabsToRight(tid)),
                false,
            );
            push_ctx(
                &mut list_regions,
                &mut y,
                IconId::Close,
                "Diğerlerini Kapat",
                "",
                data.target_has_other_tabs
                    .then_some(PopupAction::CloseOtherTabs(tid)),
                false,
            );
            push_ctx(
                &mut list_regions,
                &mut y,
                IconId::Reload,
                "Kapatılanı Geri Aç",
                "Ctrl+Shift+T",
                data.can_reopen_closed
                    .then_some(PopupAction::ReopenClosedTab),
                false,
            );
            push_ctx(
                &mut list_regions,
                &mut y,
                IconId::Close,
                "Yinelenen Sekmeleri Kapat",
                "",
                Some(PopupAction::CloseDuplicateTabs),
                false,
            );

            list_regions.push(HitRegion {
                clip: Some(list_clip),
                rect: Rect::new(pad, y + s(4), inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += s(10);

            push_ctx(
                &mut list_regions,
                &mut y,
                IconId::Close,
                "Kapat",
                if data.target_is_focused { "Ctrl+W" } else { "" },
                Some(PopupAction::CloseTab(tid)),
                true,
            );

            let total_h = (y + s(6)) - list_clip.y;
            let calc_max = (total_h - list_clip.h).max(0);
            let clamped = scroll_offset.clamp(0, calc_max);
            for r in &mut list_regions {
                r.rect.y -= clamped;
            }
            regions.extend(list_regions);
            max_scroll = calc_max;
        }

        PopupKind::NavHistoryMenu { forward, entries } => {
            let mut y = s(10);
            let close_sz = s(22);
            let header = if *forward {
                "İleri Geçmişi"
            } else {
                "Geri Geçmişi"
            };
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, (inner_w - close_sz - s(6)).max(40), s(24)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: header.to_string(),
                    font_logical: 12,
                    bold: true,
                    mono: false,
                    muted: false,
                    align: TextAlign::Left,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + inner_w - close_sz, y + s(1), close_sz, close_sz),
                action: Some(PopupAction::Dismiss),
                kind: RegionKind::IconButton {
                    icon: IconId::Close,
                },
            });
            y += s(28);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += 1 + s(6);

            let list_clip = Rect::new(0, y, width, (height - y - s(6)).max(s(36)));
            content_clip = Some(list_clip);

            let row_h = s(36);
            let mut list_regions = Vec::with_capacity(entries.len());
            let mut cur_y = y;
            for (hist_idx, url) in entries.iter().take(12) {
                let icon = if url.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://")) {
                    IconId::Lock
                } else if crate::config::canonical_internal_url(url).is_some() {
                    IconId::Home
                } else {
                    IconId::Globe
                };
                let display_url = crate::url_input::format_display_url(url);
                let title = match crate::config::canonical_internal_url(url) {
                    Some(crate::config::HOME_PAGE_URL) => "Yeni Sekme".to_string(),
                    Some(crate::config::SETTINGS_PAGE_URL) => "Ayarlar".to_string(),
                    Some(crate::config::HISTORY_PAGE_URL) => "Geçmiş".to_string(),
                    Some(crate::config::DOWNLOADS_PAGE_URL) => "İndirmeler".to_string(),
                    Some(crate::config::PASSWORDS_PAGE_URL) => "Şifre Kasası".to_string(),
                    _ => extract_domain(url).unwrap_or_else(|| display_url.clone()),
                };
                list_regions.push(HitRegion {
                    clip: Some(list_clip),
                    rect: Rect::new(s(6), cur_y, width - s(12), row_h),
                    action: Some(PopupAction::JumpTabHistory(*hist_idx)),
                    kind: RegionKind::ListRow {
                        icon,
                        title,
                        subtitle: display_url,
                        badge: None,
                    },
                });
                cur_y += row_h;
            }
            let total_h = (cur_y + s(4)) - list_clip.y;
            let calc_max = (total_h - list_clip.h).max(0);
            let clamped = scroll_offset.clamp(0, calc_max);
            for r in &mut list_regions {
                r.rect.y -= clamped;
            }
            regions.extend(list_regions);
            max_scroll = calc_max;
        }

        PopupKind::WorkspaceContextMenu {
            workspace_id,
            renaming,
            name_draft,
        } => {
            let ws_id = *workspace_id;
            let ws_name = data
                .workspaces
                .iter()
                .find(|(id, _, _)| *id == ws_id)
                .map(|(_, name, _)| name.as_str())
                .unwrap_or("Çalışma Alanı");
            if *renaming {
                let mut y = s(12);
                let close_sz = s(22);
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, (inner_w - close_sz - s(6)).max(40), s(24)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: "Çalışma Alanını Adlandır".to_string(),
                        font_logical: 12,
                        bold: true,
                        mono: false,
                        muted: false,
                        align: TextAlign::Left,
                    },
                });
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad + inner_w - close_sz, y + s(1), close_sz, close_sz),
                    action: Some(PopupAction::Dismiss),
                    kind: RegionKind::IconButton {
                        icon: IconId::Close,
                    },
                });
                y += s(30);
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, inner_w, s(30)),
                    action: None,
                    kind: RegionKind::InfoBox {
                        text: String::new(),
                        mono: false,
                    },
                });
                y += s(40);
                let gap = s(8);
                let half_w = (inner_w - gap) / 2;
                let can_save = !name_draft.trim().is_empty();
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, half_w, s(30)),
                    action: Some(PopupAction::Dismiss),
                    kind: RegionKind::PillButton {
                        label: "Vazgeç".to_string(),
                        active: false,
                        primary: false,
                        disabled: false,
                    },
                });
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad + half_w + gap, y, inner_w - half_w - gap, s(30)),
                    action: can_save
                        .then(|| PopupAction::RenameWorkspace(ws_id, name_draft.clone())),
                    kind: RegionKind::PillButton {
                        label: "Kaydet".to_string(),
                        active: false,
                        primary: can_save,
                        disabled: !can_save,
                    },
                });
            } else {
                let mut y = s(8);
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, inner_w, s(22)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: ws_name.to_string(),
                        font_logical: 11,
                        bold: true,
                        mono: false,
                        muted: true,
                        align: TextAlign::Left,
                    },
                });
                y += s(24);
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y + s(3), inner_w, 1),
                    action: None,
                    kind: RegionKind::Divider,
                });
                y += s(9);

                let row_h = s(30);
                let push_ws_row = |regions: &mut Vec<HitRegion>,
                                   y: &mut i32,
                                   icon: IconId,
                                   label: &str,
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
                            shortcut: String::new(),
                            disabled,
                            danger,
                        },
                    });
                    *y += row_h;
                };
                push_ws_row(
                    &mut regions,
                    &mut y,
                    IconId::Sleep,
                    "Pasif Sekmeleri Uyut",
                    Some(PopupAction::SleepWorkspaceInactiveTabs(ws_id)),
                    false,
                );
                push_ws_row(
                    &mut regions,
                    &mut y,
                    IconId::Plus,
                    "Yeni Çalışma Alanı (+)",
                    Some(PopupAction::CreateWorkspaceQuick),
                    false,
                );
                push_ws_row(
                    &mut regions,
                    &mut y,
                    IconId::Settings,
                    "Yeniden Adlandır...",
                    Some(PopupAction::BeginRenameWorkspace(ws_id)),
                    false,
                );
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y + s(4), inner_w, 1),
                    action: None,
                    kind: RegionKind::Divider,
                });
                y += s(9);
                push_ws_row(
                    &mut regions,
                    &mut y,
                    IconId::Close,
                    "Çalışma Alanını Sil",
                    (data.workspaces.len() > 1)
                        .then_some(PopupAction::DeleteWorkspaceFromMenu(ws_id)),
                    true,
                );
            }
        }

        PopupKind::TabGroupContextMenu {
            group_id,
            renaming,
            name_draft,
        } => {
            let gid = *group_id;
            let (grp_name, grp_color) = data
                .active_workspace_groups
                .iter()
                .find(|(id, _, _)| *id == gid)
                .map(|(_, name, color)| (name.as_str(), *color))
                .unwrap_or(("Sekme Grubu", crate::session::TabGroupColor::Blue));
            if *renaming {
                let mut y = s(12);
                let close_sz = s(22);
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, (inner_w - close_sz - s(6)).max(40), s(24)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: "Sekme Grubunu Adlandır".to_string(),
                        font_logical: 12,
                        bold: true,
                        mono: false,
                        muted: false,
                        align: TextAlign::Left,
                    },
                });
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad + inner_w - close_sz, y + s(1), close_sz, close_sz),
                    action: Some(PopupAction::Dismiss),
                    kind: RegionKind::IconButton {
                        icon: IconId::Close,
                    },
                });
                y += s(30);
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, inner_w, s(30)),
                    action: None,
                    kind: RegionKind::InfoBox {
                        text: String::new(),
                        mono: false,
                    },
                });
                y += s(40);
                let gap = s(8);
                let half_w = (inner_w - gap) / 2;
                let can_save = !name_draft.trim().is_empty();
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, half_w, s(30)),
                    action: Some(PopupAction::Dismiss),
                    kind: RegionKind::PillButton {
                        label: "Vazgeç".to_string(),
                        active: false,
                        primary: false,
                        disabled: false,
                    },
                });
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad + half_w + gap, y, inner_w - half_w - gap, s(30)),
                    action: can_save
                        .then(|| PopupAction::RenameTabGroup(gid, name_draft.clone())),
                    kind: RegionKind::PillButton {
                        label: "Kaydet".to_string(),
                        active: false,
                        primary: can_save,
                        disabled: !can_save,
                    },
                });
            } else {
                let mut y = s(8);
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y, inner_w, s(22)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: grp_name.to_string(),
                        font_logical: 11,
                        bold: true,
                        mono: false,
                        muted: true,
                        align: TextAlign::Left,
                    },
                });
                y += s(24);
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y + s(3), inner_w, 1),
                    action: None,
                    kind: RegionKind::Divider,
                });
                y += s(9);

                // 6-color quick picker swatch row.
                let colors = crate::session::TabGroupColor::all();
                let sw_sz = s(22);
                let sw_gap = ((inner_w - (colors.len() as i32) * sw_sz)
                    / (colors.len().saturating_sub(1).max(1) as i32))
                    .clamp(s(4), s(16));
                let total_sw_w = (colors.len() as i32) * sw_sz
                    + ((colors.len().saturating_sub(1)) as i32) * sw_gap;
                let mut sx = pad + ((inner_w - total_sw_w) / 2).max(0);
                for &col in colors {
                    regions.push(HitRegion {
                        clip: None,
                        rect: Rect::new(sx, y + s(4), sw_sz, sw_sz),
                        action: Some(PopupAction::SetTabGroupColor(gid, col)),
                        kind: RegionKind::TabGroupColorSwatch {
                            color: col,
                            selected: col == grp_color,
                        },
                    });
                    sx += sw_sz + sw_gap;
                }
                y += s(32);

                let row_h = s(30);
                let push_grp_row = |regions: &mut Vec<HitRegion>,
                                    y: &mut i32,
                                    icon: IconId,
                                    label: &str,
                                    action: PopupAction,
                                    danger: bool| {
                    regions.push(HitRegion {
                        clip: None,
                        rect: Rect::new(s(6), *y, width - s(12), row_h),
                        action: Some(action),
                        kind: RegionKind::MenuRow {
                            icon,
                            label: label.to_string(),
                            shortcut: String::new(),
                            disabled: false,
                            danger,
                        },
                    });
                    *y += row_h;
                };
                push_grp_row(
                    &mut regions,
                    &mut y,
                    IconId::Settings,
                    "Yeniden Adlandır...",
                    PopupAction::BeginRenameTabGroup(gid),
                    false,
                );
                let color_lbl = format!("Renk Değiştir ({})", grp_color.label_tr());
                push_grp_row(
                    &mut regions,
                    &mut y,
                    IconId::Bolt,
                    &color_lbl,
                    PopupAction::CycleTabGroupColor(gid),
                    false,
                );
                push_grp_row(
                    &mut regions,
                    &mut y,
                    IconId::Sleep,
                    "Gruptakileri Uyut",
                    PopupAction::SleepTabGroup(gid),
                    false,
                );
                push_grp_row(
                    &mut regions,
                    &mut y,
                    IconId::Split,
                    "Grubu Dağıt",
                    PopupAction::UngroupTabGroup(gid),
                    false,
                );
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(pad, y + s(4), inner_w, 1),
                    action: None,
                    kind: RegionKind::Divider,
                });
                y += s(9);
                push_grp_row(
                    &mut regions,
                    &mut y,
                    IconId::Close,
                    "Grubu Kapat",
                    PopupAction::CloseTabGroup(gid),
                    true,
                );
            }
        }

        PopupKind::SavePasswordPopover(model) => {
            let mut y = s(12);
            let close_sz = s(24);
            let heading = if model.is_update {
                "Şifreyi Güncelle?"
            } else {
                "Şifre Kaydedilsin mi?"
            };
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, (inner_w - close_sz - s(6)).max(40), s(22)),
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
            y += s(24);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, s(18)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: model.host.clone(),
                    font_logical: 10,
                    bold: false,
                    mono: true,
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

            let user_display = if model.username.trim().is_empty() {
                "(Kullanıcı adı yok)".to_string()
            } else {
                model.username.clone()
            };
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, s(28)),
                action: None,
                kind: RegionKind::InfoBox {
                    text: user_display,
                    mono: false,
                },
            });
            y += s(34);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, s(28)),
                action: None,
                kind: RegionKind::InfoBox {
                    text: model.password_mask.clone(),
                    mono: true,
                },
            });
            y += s(38);

            let gap = s(8);
            let save_w = (inner_w - gap) / 2;
            let save_label = if model.is_update { "Güncelle" } else { "Kaydet" };
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, save_w, s(30)),
                action: Some(PopupAction::ConfirmSaveCapturedPassword),
                kind: RegionKind::PillButton {
                    label: save_label.to_string(),
                    active: true,
                    primary: true,
                    disabled: false,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad + save_w + gap, y, inner_w - save_w - gap, s(30)),
                action: Some(PopupAction::Dismiss),
                kind: RegionKind::PillButton {
                    label: "Kapat".to_string(),
                    active: false,
                    primary: false,
                    disabled: false,
                },
            });
            y += s(36);
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y, inner_w, s(28)),
                action: Some(PopupAction::NeverSavePasswordForDomain(model.host.clone())),
                kind: RegionKind::PillButton {
                    label: "Bu sitede sorma".to_string(),
                    active: false,
                    primary: false,
                    disabled: false,
                },
            });
        }

        PopupKind::UrlBarContextMenu(model) => {
            let mut y = s(8);
            let row_h = s(30);
            let push_url_ctx = |regions: &mut Vec<HitRegion>,
                                y: &mut i32,
                                icon: IconId,
                                label: &str,
                                shortcut: &str,
                                action: Option<PopupAction>| {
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
                        danger: false,
                    },
                });
                *y += row_h;
            };

            push_url_ctx(
                &mut regions,
                &mut y,
                IconId::Close,
                "Kes",
                "Ctrl+X",
                model.has_selection.then_some(PopupAction::UrlBarCut),
            );
            push_url_ctx(
                &mut regions,
                &mut y,
                IconId::Globe,
                "Kopyala",
                "Ctrl+C",
                model.has_selection.then_some(PopupAction::UrlBarCopy),
            );
            push_url_ctx(
                &mut regions,
                &mut y,
                IconId::Shield,
                "Temiz Bağlantıyı Kopyala",
                "Ctrl+Shift+C",
                model.can_copy_clean.then_some(PopupAction::UrlBarCopyClean),
            );
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(pad, y + s(4), inner_w, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            y += s(9);
            push_url_ctx(
                &mut regions,
                &mut y,
                IconId::Plus,
                "Yapıştır",
                "Ctrl+V",
                model.can_paste.then_some(PopupAction::UrlBarPaste),
            );
            push_url_ctx(
                &mut regions,
                &mut y,
                IconId::Forward,
                "Yapıştır ve Git",
                "Ctrl+Shift+V",
                model.can_paste.then_some(PopupAction::UrlBarPasteAndGo),
            );
            push_url_ctx(
                &mut regions,
                &mut y,
                IconId::Split,
                "Tümünü Seç",
                "Ctrl+A",
                model.has_text.then_some(PopupAction::UrlBarSelectAll),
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

