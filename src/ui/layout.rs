use crate::config::TabBarPosition;
use crate::session::{TabId, WorkspaceId};

const TOP_BAR_HEIGHT_LOGICAL: i32 = 36;
const TOP_TAB_STRIP_HEIGHT_LOGICAL: i32 = 36;
const TOP_TOOLBAR_HEIGHT_LOGICAL: i32 = 40;
pub const BOOKMARKS_BAR_HEIGHT_LOGICAL: i32 = 30;
const TOP_TAB_MIN_WIDTH_LOGICAL: i32 = 116;
const TOP_TAB_MAX_WIDTH_LOGICAL: i32 = 210;
pub(crate) const TOP_TAB_PINNED_WIDTH_LOGICAL: i32 = 38;
pub(crate) const TOP_TAB_HEIGHT_LOGICAL: i32 = 30;
const TOP_TAB_GAP_LOGICAL: i32 = 4;
const TOP_TAB_NEW_BTN_SIZE_LOGICAL: i32 = 28;
pub(crate) const RAIL_COLLAPSED_WIDTH_LOGICAL: i32 = 48;
pub(crate) const RAIL_EXPANDED_WIDTH_LOGICAL: i32 = 190;
const CANVAS_PAD_LOGICAL: i32 = 6;
const SPLIT_GAP_LOGICAL: i32 = 6;
const URL_MAX_WIDTH_LOGICAL: i32 = 560;
pub(crate) const TAB_ROW_HEIGHT_LOGICAL: i32 = 34;
pub(crate) const TAB_ROW_GAP_LOGICAL: i32 = 4;
pub(crate) const GROUP_HEADER_HEIGHT_LOGICAL: i32 = 24;
pub(crate) const GROUP_HEADER_NARROW_HEIGHT_LOGICAL: i32 = 22;
pub(crate) const NEW_TAB_HEIGHT_LOGICAL: i32 = 32;
pub(crate) const SPLIT_HEADER_HEIGHT_LOGICAL: i32 = 26;
const SPLIT_HEADER_BTN_SIZE_LOGICAL: i32 = 20;
pub(crate) const MUTE_BTN_SIZE_LOGICAL: i32 = 18;
const MIN_SPLIT_RATIO: f32 = 0.30;
const MAX_SPLIT_RATIO: f32 = 0.70;
const DEFAULT_SPLIT_RATIO: f32 = 0.50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const ZERO: Rect = Rect {
        x: 0,
        y: 0,
        w: 0,
        h: 0,
    };

    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self {
            x,
            y,
            w: if w < 0 { 0 } else { w },
            h: if h < 0 { 0 } else { h },
        }
    }

    pub const fn right(self) -> i32 {
        self.x.saturating_add(self.w)
    }

    pub const fn bottom(self) -> i32 {
        self.y.saturating_add(self.h)
    }

    pub const fn is_empty(self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    pub const fn contains(self, px: i32, py: i32) -> bool {
        if self.is_empty() {
            return false;
        }
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutTabGroup {
    pub id: u64,
    pub name: String,
    pub collapsed: bool,
    pub tab_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutOptions {
    pub tab_bar_position: TabBarPosition,
    pub show_home_button: bool,
    pub show_ram_pill: bool,
    pub show_workspaces: bool,
    pub show_passwords_btn: bool,
    pub show_zoom_pill: bool,
    pub show_downloads_btn: bool,
    pub show_media_hub: bool,
    pub show_game_mode_btn: bool,
    pub show_bookmark_star: bool,
    pub show_reader_btn: bool,
    pub url_security_pill_width_logical: i32,
    pub is_private: bool,
    pub show_bookmarks_bar: bool,
    pub bookmark_bar_widths_logical: Vec<i32>,
    pub audio_tab_ids: Vec<TabId>,
    pub pinned_tab_ids: Vec<TabId>,
    pub tab_groups: Vec<LayoutTabGroup>,
    pub tab_group_memberships: Vec<(TabId, u64)>,
    pub sidebar_width_override_logical: Option<i32>,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        Self {
            tab_bar_position: TabBarPosition::Left,
            show_home_button: true,
            show_ram_pill: true,
            show_workspaces: true,
            show_passwords_btn: false,
            show_zoom_pill: false,
            show_downloads_btn: false,
            show_media_hub: false,
            show_game_mode_btn: false,
            show_bookmark_star: false,
            show_reader_btn: false,
            url_security_pill_width_logical: 0,
            is_private: false,
            show_bookmarks_bar: false,
            bookmark_bar_widths_logical: Vec::new(),
            audio_tab_ids: Vec::new(),
            pinned_tab_ids: Vec::new(),
            tab_groups: Vec::new(),
            tab_group_memberships: Vec::new(),
            sidebar_width_override_logical: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromeLayout {
    pub window: Rect,
    pub top_tab_strip: Rect,
    pub top_bar: Rect,
    pub bookmarks_bar: Rect,
    pub bookmark_bar_items: Vec<(usize, Rect)>,
    pub bookmarks_bar_overflow: Rect,
    pub bookmark_bar_overflow_idx: Option<usize>,
    pub left_rail: Rect,
    pub sidebar_toggle_btn: Rect,
    pub back_btn: Rect,
    pub forward_btn: Rect,
    pub reload_btn: Rect,
    pub home_btn: Rect,
    pub url_box: Rect,
    pub url_security_btn: Rect,
    pub url_reader_btn: Rect,
    pub url_bookmark_btn: Rect,
    pub shield_btn: Rect,
    pub zoom_btn: Rect,
    pub passwords_btn: Rect,
    pub downloads_btn: Rect,
    pub media_hub_btn: Rect,
    pub game_mode_btn: Rect,
    pub split_btn: Rect,
    pub ram_btn: Rect,
    pub menu_btn: Rect,
    pub win_min_btn: Rect,
    pub win_max_btn: Rect,
    pub win_close_btn: Rect,
    pub tab_list_clip: Rect,
    pub tab_rects: Vec<(TabId, Rect, Rect)>,
    pub tab_mute_rects: Vec<(TabId, Rect)>,
    pub tab_group_rects: Vec<(u64, Rect)>,
    pub new_tab_btn: Rect,
    pub workspace_rects: Vec<(WorkspaceId, Rect)>,
    pub settings_btn: Rect,
    pub canvas_outer: Rect,
    pub primary_webview: Rect,
    pub secondary_webview: Option<Rect>,
    pub split_divider: Option<Rect>,
    pub split_left_header: Rect,
    pub split_left_close: Rect,
    pub split_swap_btn: Rect,
    pub split_right_header: Rect,
    pub split_right_close: Rect,
    pub max_tab_scroll: i32,
    pub is_top_tabs: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    None,
    DragArea,
    SidebarToggle,
    Back,
    Forward,
    Reload,
    Home,
    UrlSecurity,
    UrlReader,
    UrlBox,
    UrlBookmark,
    Shield,
    ZoomPill,
    Passwords,
    Downloads,
    MediaHub,
    GameMode,
    SplitToggle,
    RamPill,
    Menu,
    WinMin,
    WinMax,
    WinClose,
    Tab(TabId),
    TabMute(TabId),
    TabClose(TabId),
    TabGroupHeader(u64),
    NewTab,
    Workspace(WorkspaceId),
    Settings,
    SplitDivider,
    SplitHeaderLeft,
    SplitHeaderRight,
    SplitCloseLeft,
    SplitCloseRight,
    SplitSwap,
    BookmarkBarItem(usize),
    BookmarkBarOverflow,
}

/// Scales a logical pixel measurement by `dpi_scale` (clamped to `1.0..=4.0`, non-finite -> `1.0`).
pub fn scale_px(logical: i32, dpi_scale: f32) -> i32 {
    let scale = if dpi_scale.is_finite() {
        dpi_scale.clamp(1.0, 4.0)
    } else {
        1.0
    };
    let scaled = (logical as f64 * scale as f64).round();
    scaled.clamp(i32::MIN as f64, i32::MAX as f64) as i32
}

/// Estimates a compact logical chip width (`56..=150` logical px) for a bookmarks bar item.
pub fn bookmark_chip_logical_width(title: &str) -> i32 {
    let chars = title.trim().chars().count().clamp(1, 22) as i32;
    (35 + (chars * 13 + 1) / 2).clamp(56, 150)
}

/// Estimates a compact logical chip width (`64..=160` logical px) for a bookmarks bar folder chip
/// (folder icon + group name + tiny chevron).
pub fn bookmark_folder_chip_logical_width(group_name: &str) -> i32 {
    let chars = group_name.trim().chars().count().clamp(1, 22) as i32;
    (48 + (chars * 13 + 1) / 2).clamp(64, 160)
}

fn layout_bookmarks_bar(
    bar: Rect,
    dpi_scale: f32,
    widths_logical: &[i32],
) -> (Vec<(usize, Rect)>, Rect, Option<usize>) {
    if bar.is_empty() || widths_logical.is_empty() {
        return (Vec::new(), Rect::ZERO, None);
    }
    let pad_x = scale_px(8, dpi_scale);
    let gap = scale_px(4, dpi_scale);
    let chip_h = scale_px(22, dpi_scale).min((bar.h - scale_px(4, dpi_scale)).max(1));
    let chip_y = bar.y + (bar.h - chip_h) / 2;
    let ov_w = scale_px(24, dpi_scale);
    let avail = (bar.w - 2 * pad_x).max(0);
    if avail <= 0 {
        return (Vec::new(), Rect::ZERO, Some(0));
    }

    let scaled_widths: Vec<i32> = widths_logical
        .iter()
        .map(|&w| scale_px(w.clamp(40, 160), dpi_scale).max(1))
        .collect();
    let total_all: i64 = scaled_widths.iter().map(|&w| w as i64).sum::<i64>()
        + (scaled_widths.len().saturating_sub(1) as i64) * (gap as i64);

    if total_all <= avail as i64 {
        let mut items = Vec::with_capacity(scaled_widths.len());
        let mut cur_x = bar.x + pad_x;
        for (idx, w) in scaled_widths.into_iter().enumerate() {
            items.push((idx, Rect::new(cur_x, chip_y, w, chip_h)));
            cur_x += w + gap;
        }
        return (items, Rect::ZERO, None);
    }

    let overflow = if avail >= ov_w {
        Rect::new(bar.right() - pad_x - ov_w, chip_y, ov_w, chip_h)
    } else {
        Rect::ZERO
    };
    let chips_limit = if !overflow.is_empty() {
        (overflow.x - gap).max(bar.x + pad_x)
    } else {
        bar.right() - pad_x
    };
    let mut items = Vec::new();
    let mut cur_x = bar.x + pad_x;
    let mut overflow_idx = None;
    for (idx, w) in scaled_widths.into_iter().enumerate() {
        if cur_x + w > chips_limit {
            overflow_idx = Some(idx);
            break;
        }
        items.push((idx, Rect::new(cur_x, chip_y, w, chip_h)));
        cur_x += w + gap;
    }
    (items, overflow, overflow_idx)
}

/// Computes the clickable site-info / security pill rectangle inside the left end of `url_box`
/// covering the padlock / `LockWarn` icon and optional `"Güvenli değil"` / `"Güvensiz"` badge,
/// accounting for the private-mode `"Gizli"` badge so the hit threshold matches `draw_url_box`.
pub fn compute_url_security_btn(
    url_box: Rect,
    dpi_scale: f32,
    warn_pill_logical_w: i32,
    url_bookmark_btn: Rect,
    is_private: bool,
) -> Rect {
    if url_box.is_empty() || url_box.w < scale_px(40, dpi_scale) {
        return Rect::ZERO;
    }
    let left_pad = scale_px(4, dpi_scale);
    let pad_x = scale_px(9, dpi_scale);
    let btn_h = scale_px(22, dpi_scale).min((url_box.h - scale_px(4, dpi_scale)).max(1));
    let x = url_box.x + left_pad;
    let y = url_box.y + (url_box.h - btn_h) / 2;
    let base_w = scale_px(22, dpi_scale);
    let mut right_limit = url_box.right() - pad_x;
    if is_private && url_box.w >= scale_px(170, dpi_scale) {
        right_limit -= scale_px(42, dpi_scale) + scale_px(6, dpi_scale);
    } else if is_private && url_box.w >= scale_px(90, dpi_scale) {
        right_limit -= scale_px(22, dpi_scale) + scale_px(6, dpi_scale);
    }
    if !url_bookmark_btn.is_empty() {
        right_limit = right_limit.min(url_bookmark_btn.x - scale_px(4, dpi_scale));
    }
    let max_w = (right_limit - x).max(0);
    if max_w <= 0 || btn_h <= 0 {
        return Rect::ZERO;
    }
    let min_box_w = if warn_pill_logical_w >= 76 { 190 } else { 180 };
    let want_pill = warn_pill_logical_w > 0 && url_box.w >= scale_px(min_box_w, dpi_scale);
    let desired_w = if want_pill {
        let icon_sz = scale_px(13, dpi_scale).max(1);
        let text_x = url_box.x + pad_x + icon_sz + scale_px(7, dpi_scale);
        let badge_w = scale_px(warn_pill_logical_w, dpi_scale);
        if text_x + badge_w + scale_px(32, dpi_scale) < right_limit {
            // Covers pad_x(9) - left_pad(4) + icon(13) + gap(7) + pill_w + trailing(3)
            scale_px(28 + warn_pill_logical_w, dpi_scale)
        } else {
            base_w
        }
    } else {
        base_w
    };
    let w = desired_w.min(max_w);
    if w <= 0 {
        Rect::ZERO
    } else {
        Rect::new(x, y, w, btn_h)
    }
}

/// Computes the Reader Mode toggle button rectangle tucked immediately left of
/// `url_bookmark_btn` inside the right end of `url_box` when `show_reader_btn` is enabled
/// and `url_box` has sufficient room (`>= 172` logical px).
pub fn compute_url_reader_btn(
    url_box: Rect,
    dpi_scale: f32,
    show_reader_btn: bool,
    url_bookmark_btn: Rect,
    is_private: bool,
) -> Rect {
    if !show_reader_btn || url_box.is_empty() || url_box.w < scale_px(172, dpi_scale) {
        return Rect::ZERO;
    }
    let btn_sz = scale_px(20, dpi_scale).min((url_box.h - scale_px(4, dpi_scale)).max(1));
    let right_edge = if !url_bookmark_btn.is_empty() {
        url_bookmark_btn.x - scale_px(2, dpi_scale)
    } else if is_private && url_box.w >= scale_px(170, dpi_scale) {
        url_box.right() - scale_px(9, dpi_scale) - scale_px(42, dpi_scale) - scale_px(6, dpi_scale)
    } else {
        url_box.right() - scale_px(4, dpi_scale)
    };
    let x = right_edge - btn_sz;
    let y = url_box.y + (url_box.h - btn_sz) / 2;
    let min_x = url_box.x + scale_px(52, dpi_scale);
    if btn_sz <= 0 || x <= min_x {
        Rect::ZERO
    } else {
        Rect::new(x, y, btn_sz, btn_sz)
    }
}

/// Computes the bookmark star button rectangle tucked inside the right end of `url_box`
/// when `show_bookmark_star` is enabled and `url_box` is wide enough (`>= 140` logical px).
pub fn compute_url_bookmark_btn(
    url_box: Rect,
    dpi_scale: f32,
    show_bookmark_star: bool,
) -> Rect {
    if !show_bookmark_star || url_box.is_empty() || url_box.w < scale_px(140, dpi_scale) {
        return Rect::ZERO;
    }
    let btn_sz = scale_px(20, dpi_scale).min((url_box.h - scale_px(4, dpi_scale)).max(1));
    let right_pad = scale_px(4, dpi_scale);
    let x = url_box.right() - right_pad - btn_sz;
    let y = url_box.y + (url_box.h - btn_sz) / 2;
    if btn_sz <= 0 || x <= url_box.x {
        Rect::ZERO
    } else {
        Rect::new(x, y, btn_sz, btn_sz)
    }
}

/// Computes the complete zero-occlusion N1 Zen Precision chrome and webview layout
/// using default [`LayoutOptions`].
#[allow(clippy::too_many_arguments)]
pub fn compute_layout(
    win_w: i32,
    win_h: i32,
    dpi_scale: f32,
    sidebar_expanded: bool,
    fullscreen: bool,
    split_ratio: Option<f32>,
    tab_ids: &[TabId],
    tab_scroll_offset: i32,
    workspace_ids: &[WorkspaceId],
) -> ChromeLayout {
    compute_layout_with_options(
        win_w,
        win_h,
        dpi_scale,
        sidebar_expanded,
        fullscreen,
        split_ratio,
        tab_ids,
        tab_scroll_offset,
        workspace_ids,
        LayoutOptions::default(),
    )
}

/// Computes the complete zero-occlusion N1 Zen Precision chrome and webview layout
/// honoring optional chrome visibility toggles.
#[allow(clippy::too_many_arguments)]
pub fn compute_layout_with_options(
    win_w: i32,
    win_h: i32,
    dpi_scale: f32,
    sidebar_expanded: bool,
    fullscreen: bool,
    split_ratio: Option<f32>,
    tab_ids: &[TabId],
    tab_scroll_offset: i32,
    workspace_ids: &[WorkspaceId],
    options: LayoutOptions,
) -> ChromeLayout {
    let w = win_w.max(0);
    let h = win_h.max(0);
    let window = Rect::new(0, 0, w, h);

    if fullscreen || w == 0 || h == 0 {
        let canvas_outer = window;
        let split = compute_split_panes_with_headers(canvas_outer, dpi_scale, split_ratio, false);
        return ChromeLayout {
            window,
            top_tab_strip: Rect::ZERO,
            top_bar: Rect::ZERO,
            bookmarks_bar: Rect::ZERO,
            bookmark_bar_items: Vec::new(),
            bookmarks_bar_overflow: Rect::ZERO,
            bookmark_bar_overflow_idx: None,
            left_rail: Rect::ZERO,
            sidebar_toggle_btn: Rect::ZERO,
            back_btn: Rect::ZERO,
            forward_btn: Rect::ZERO,
            reload_btn: Rect::ZERO,
            home_btn: Rect::ZERO,
            url_box: Rect::ZERO,
            url_security_btn: Rect::ZERO,
            url_reader_btn: Rect::ZERO,
            url_bookmark_btn: Rect::ZERO,
            shield_btn: Rect::ZERO,
            zoom_btn: Rect::ZERO,
            passwords_btn: Rect::ZERO,
            downloads_btn: Rect::ZERO,
            media_hub_btn: Rect::ZERO,
            game_mode_btn: Rect::ZERO,
            split_btn: Rect::ZERO,
            ram_btn: Rect::ZERO,
            menu_btn: Rect::ZERO,
            win_min_btn: Rect::ZERO,
            win_max_btn: Rect::ZERO,
            win_close_btn: Rect::ZERO,
            tab_list_clip: Rect::ZERO,
            tab_rects: Vec::new(),
            tab_mute_rects: Vec::new(),
            tab_group_rects: Vec::new(),
            new_tab_btn: Rect::ZERO,
            workspace_rects: Vec::new(),
            settings_btn: Rect::ZERO,
            canvas_outer,
            primary_webview: split.primary_webview,
            secondary_webview: split.secondary_webview,
            split_divider: split.split_divider,
            split_left_header: Rect::ZERO,
            split_left_close: Rect::ZERO,
            split_swap_btn: Rect::ZERO,
            split_right_header: Rect::ZERO,
            split_right_close: Rect::ZERO,
            max_tab_scroll: 0,
            is_top_tabs: false,
        };
    }

    if options.tab_bar_position == TabBarPosition::Top {
        let strip_h = scale_px(TOP_TAB_STRIP_HEIGHT_LOGICAL, dpi_scale).min(h);
        let top_tab_strip = Rect::new(0, 0, w, strip_h);
        let strip_items = layout_top_tab_strip(
            top_tab_strip,
            dpi_scale,
            tab_ids,
            tab_scroll_offset,
            &options.audio_tab_ids,
            &options.pinned_tab_ids,
            &options.tab_groups,
            &options.tab_group_memberships,
        );

        let rem_h = h.saturating_sub(top_tab_strip.bottom());
        let toolbar_h = scale_px(TOP_TOOLBAR_HEIGHT_LOGICAL, dpi_scale).min(rem_h);
        let top_bar = Rect::new(0, top_tab_strip.bottom(), w, toolbar_h);
        let toolbar_items = layout_top_mode_toolbar(top_bar, dpi_scale, workspace_ids, &options);

        let bookmarks_bar = if options.show_bookmarks_bar {
            let bm_rem = h.saturating_sub(top_bar.bottom());
            let bm_h = scale_px(BOOKMARKS_BAR_HEIGHT_LOGICAL, dpi_scale).min(bm_rem);
            Rect::new(0, top_bar.bottom(), w, bm_h)
        } else {
            Rect::ZERO
        };
        let (bookmark_bar_items, bookmarks_bar_overflow, bookmark_bar_overflow_idx) =
            layout_bookmarks_bar(bookmarks_bar, dpi_scale, &options.bookmark_bar_widths_logical);
        let canvas_top = if !bookmarks_bar.is_empty() {
            bookmarks_bar.bottom()
        } else {
            top_bar.bottom()
        };

        let canvas_outer = Rect::new(0, canvas_top, w, h.saturating_sub(canvas_top));
        let pad = scale_px(CANVAS_PAD_LOGICAL, dpi_scale);
        let pad_x = pad.min(canvas_outer.w / 2);
        let pad_y = pad.min(canvas_outer.h / 2);
        let inner_canvas = Rect::new(
            canvas_outer.x + pad_x,
            canvas_outer.y + pad_y,
            canvas_outer.w - 2 * pad_x,
            canvas_outer.h - 2 * pad_y,
        );
        let split = compute_split_panes_with_headers(inner_canvas, dpi_scale, split_ratio, true);
        let url_bookmark_btn = compute_url_bookmark_btn(
            toolbar_items.url_box,
            dpi_scale,
            options.show_bookmark_star,
        );
        let url_reader_btn = compute_url_reader_btn(
            toolbar_items.url_box,
            dpi_scale,
            options.show_reader_btn,
            url_bookmark_btn,
            options.is_private,
        );
        let url_right_guard = if !url_reader_btn.is_empty() {
            url_reader_btn
        } else {
            url_bookmark_btn
        };
        let url_security_btn = compute_url_security_btn(
            toolbar_items.url_box,
            dpi_scale,
            options.url_security_pill_width_logical,
            url_right_guard,
            options.is_private,
        );

        return ChromeLayout {
            window,
            top_tab_strip,
            top_bar,
            bookmarks_bar,
            bookmark_bar_items,
            bookmarks_bar_overflow,
            bookmark_bar_overflow_idx,
            left_rail: Rect::ZERO,
            sidebar_toggle_btn: Rect::ZERO,
            back_btn: toolbar_items.back_btn,
            forward_btn: toolbar_items.forward_btn,
            reload_btn: toolbar_items.reload_btn,
            home_btn: toolbar_items.home_btn,
            url_box: toolbar_items.url_box,
            url_security_btn,
            url_reader_btn,
            url_bookmark_btn,
            shield_btn: toolbar_items.shield_btn,
            zoom_btn: toolbar_items.zoom_btn,
            passwords_btn: toolbar_items.passwords_btn,
            downloads_btn: toolbar_items.downloads_btn,
            media_hub_btn: toolbar_items.media_hub_btn,
            game_mode_btn: toolbar_items.game_mode_btn,
            split_btn: toolbar_items.split_btn,
            ram_btn: toolbar_items.ram_btn,
            menu_btn: toolbar_items.menu_btn,
            win_min_btn: strip_items.win_min_btn,
            win_max_btn: strip_items.win_max_btn,
            win_close_btn: strip_items.win_close_btn,
            tab_list_clip: strip_items.tab_list_clip,
            tab_rects: strip_items.tab_rects,
            tab_mute_rects: strip_items.tab_mute_rects,
            tab_group_rects: strip_items.tab_group_rects,
            new_tab_btn: strip_items.new_tab_btn,
            workspace_rects: toolbar_items.workspace_rects,
            settings_btn: toolbar_items.settings_btn,
            canvas_outer,
            primary_webview: split.primary_webview,
            secondary_webview: split.secondary_webview,
            split_divider: split.split_divider,
            split_left_header: split.split_left_header,
            split_left_close: split.split_left_close,
            split_swap_btn: split.split_swap_btn,
            split_right_header: split.split_right_header,
            split_right_close: split.split_right_close,
            max_tab_scroll: strip_items.max_tab_scroll,
            is_top_tabs: true,
        };
    }

    let top_bar_h = scale_px(TOP_BAR_HEIGHT_LOGICAL, dpi_scale).min(h);
    let top_bar = Rect::new(0, 0, w, top_bar_h);
    let top_items = layout_top_bar(top_bar, dpi_scale, &options);

    let target_rail_logical = if let Some(override_w) = options.sidebar_width_override_logical {
        override_w.clamp(RAIL_COLLAPSED_WIDTH_LOGICAL, 220)
    } else if sidebar_expanded {
        RAIL_EXPANDED_WIDTH_LOGICAL
    } else {
        RAIL_COLLAPSED_WIDTH_LOGICAL
    };
    let desired_rail_w = scale_px(target_rail_logical, dpi_scale);
    let rail_w = desired_rail_w.min(w);
    let rail_h = h.saturating_sub(top_bar.bottom());
    let left_rail = Rect::new(0, top_bar.bottom(), rail_w, rail_h);
    let rail_items = layout_left_rail(
        left_rail,
        dpi_scale,
        sidebar_expanded,
        target_rail_logical,
        tab_ids,
        tab_scroll_offset,
        workspace_ids,
        options.show_workspaces,
        &options.audio_tab_ids,
        &options.pinned_tab_ids,
        &options.tab_groups,
        &options.tab_group_memberships,
    );

    let bookmarks_bar = if options.show_bookmarks_bar {
        let bm_w = w.saturating_sub(left_rail.right());
        let bm_rem = h.saturating_sub(top_bar.bottom());
        let bm_h = scale_px(BOOKMARKS_BAR_HEIGHT_LOGICAL, dpi_scale).min(bm_rem);
        Rect::new(left_rail.right(), top_bar.bottom(), bm_w, bm_h)
    } else {
        Rect::ZERO
    };
    let (bookmark_bar_items, bookmarks_bar_overflow, bookmark_bar_overflow_idx) =
        layout_bookmarks_bar(bookmarks_bar, dpi_scale, &options.bookmark_bar_widths_logical);
    let canvas_top = if !bookmarks_bar.is_empty() {
        bookmarks_bar.bottom()
    } else {
        top_bar.bottom()
    };

    let canvas_outer = Rect::new(
        left_rail.right(),
        canvas_top,
        w.saturating_sub(left_rail.right()),
        h.saturating_sub(canvas_top),
    );
    let pad = scale_px(CANVAS_PAD_LOGICAL, dpi_scale);
    let pad_x = pad.min(canvas_outer.w / 2);
    let pad_y = pad.min(canvas_outer.h / 2);
    let inner_canvas = Rect::new(
        canvas_outer.x + pad_x,
        canvas_outer.y + pad_y,
        canvas_outer.w - 2 * pad_x,
        canvas_outer.h - 2 * pad_y,
    );
    let split = compute_split_panes_with_headers(inner_canvas, dpi_scale, split_ratio, true);
    let url_bookmark_btn = compute_url_bookmark_btn(
        top_items.url_box,
        dpi_scale,
        options.show_bookmark_star,
    );
    let url_reader_btn = compute_url_reader_btn(
        top_items.url_box,
        dpi_scale,
        options.show_reader_btn,
        url_bookmark_btn,
        options.is_private,
    );
    let url_right_guard = if !url_reader_btn.is_empty() {
        url_reader_btn
    } else {
        url_bookmark_btn
    };
    let url_security_btn = compute_url_security_btn(
        top_items.url_box,
        dpi_scale,
        options.url_security_pill_width_logical,
        url_right_guard,
        options.is_private,
    );

    ChromeLayout {
        window,
        top_tab_strip: Rect::ZERO,
        top_bar,
        bookmarks_bar,
        bookmark_bar_items,
        bookmarks_bar_overflow,
        bookmark_bar_overflow_idx,
        left_rail,
        sidebar_toggle_btn: top_items.sidebar_toggle_btn,
        back_btn: top_items.back_btn,
        forward_btn: top_items.forward_btn,
        reload_btn: top_items.reload_btn,
        home_btn: top_items.home_btn,
        url_box: top_items.url_box,
        url_security_btn,
        url_reader_btn,
        url_bookmark_btn,
        shield_btn: top_items.shield_btn,
        zoom_btn: top_items.zoom_btn,
        passwords_btn: top_items.passwords_btn,
        downloads_btn: top_items.downloads_btn,
        media_hub_btn: top_items.media_hub_btn,
        game_mode_btn: top_items.game_mode_btn,
        split_btn: top_items.split_btn,
        ram_btn: top_items.ram_btn,
        menu_btn: top_items.menu_btn,
        win_min_btn: top_items.win_min_btn,
        win_max_btn: top_items.win_max_btn,
        win_close_btn: top_items.win_close_btn,
        tab_list_clip: rail_items.tab_list_clip,
        tab_rects: rail_items.tab_rects,
        tab_mute_rects: rail_items.tab_mute_rects,
        tab_group_rects: rail_items.tab_group_rects,
        new_tab_btn: rail_items.new_tab_btn,
        workspace_rects: rail_items.workspace_rects,
        settings_btn: rail_items.settings_btn,
        canvas_outer,
        primary_webview: split.primary_webview,
        secondary_webview: split.secondary_webview,
        split_divider: split.split_divider,
        split_left_header: split.split_left_header,
        split_left_close: split.split_left_close,
        split_swap_btn: split.split_swap_btn,
        split_right_header: split.split_right_header,
        split_right_close: split.split_right_close,
        max_tab_scroll: rail_items.max_tab_scroll,
        is_top_tabs: false,
    }
}

/// Hit-tests pointer coordinates against all interactive chrome targets in priority order.
pub fn hit_test(layout: &ChromeLayout, x: i32, y: i32) -> HitTarget {
    if !layout.window.contains(x, y) {
        return HitTarget::None;
    }

    if layout.is_top_tabs {
        if layout.win_min_btn.contains(x, y) {
            return HitTarget::WinMin;
        }
        if layout.win_max_btn.contains(x, y) {
            return HitTarget::WinMax;
        }
        if layout.win_close_btn.contains(x, y) {
            return HitTarget::WinClose;
        }
        if layout.new_tab_btn.contains(x, y) {
            return HitTarget::NewTab;
        }
        if layout.tab_list_clip.contains(x, y) {
            for &(group_id, group_rect) in &layout.tab_group_rects {
                if group_rect.contains(x, y) {
                    return HitTarget::TabGroupHeader(group_id);
                }
            }
            for &(tab_id, tab_rect, close_rect) in &layout.tab_rects {
                if close_rect.contains(x, y) {
                    return HitTarget::TabClose(tab_id);
                }
                if let Some(&(_, mute_rect)) =
                    layout.tab_mute_rects.iter().find(|&&(id, _)| id == tab_id)
                {
                    if mute_rect.contains(x, y) {
                        return HitTarget::TabMute(tab_id);
                    }
                }
                if tab_rect.contains(x, y) {
                    return HitTarget::Tab(tab_id);
                }
            }
        }
        if layout.top_tab_strip.contains(x, y) {
            return HitTarget::DragArea;
        }

        let top_targets = [
            (layout.back_btn, HitTarget::Back),
            (layout.forward_btn, HitTarget::Forward),
            (layout.reload_btn, HitTarget::Reload),
            (layout.home_btn, HitTarget::Home),
            (layout.url_security_btn, HitTarget::UrlSecurity),
            (layout.url_reader_btn, HitTarget::UrlReader),
            (layout.url_bookmark_btn, HitTarget::UrlBookmark),
            (layout.url_box, HitTarget::UrlBox),
            (layout.shield_btn, HitTarget::Shield),
            (layout.zoom_btn, HitTarget::ZoomPill),
            (layout.passwords_btn, HitTarget::Passwords),
            (layout.downloads_btn, HitTarget::Downloads),
            (layout.media_hub_btn, HitTarget::MediaHub),
            (layout.game_mode_btn, HitTarget::GameMode),
            (layout.split_btn, HitTarget::SplitToggle),
            (layout.ram_btn, HitTarget::RamPill),
            (layout.settings_btn, HitTarget::Settings),
            (layout.menu_btn, HitTarget::Menu),
        ];
        for (rect, target) in top_targets {
            if rect.contains(x, y) {
                return target;
            }
        }
        for &(ws_id, ws_rect) in &layout.workspace_rects {
            if ws_rect.contains(x, y) {
                return HitTarget::Workspace(ws_id);
            }
        }
        if layout.top_bar.contains(x, y) {
            return HitTarget::DragArea;
        }
        if layout.bookmarks_bar.contains(x, y) {
            if layout.bookmarks_bar_overflow.contains(x, y) {
                return HitTarget::BookmarkBarOverflow;
            }
            for &(idx, rect) in &layout.bookmark_bar_items {
                if rect.contains(x, y) {
                    return HitTarget::BookmarkBarItem(idx);
                }
            }
            return HitTarget::None;
        }
        if layout.split_left_close.contains(x, y) {
            return HitTarget::SplitCloseLeft;
        }
        if layout.split_swap_btn.contains(x, y) {
            return HitTarget::SplitSwap;
        }
        if layout.split_right_close.contains(x, y) {
            return HitTarget::SplitCloseRight;
        }
        if layout.split_left_header.contains(x, y) {
            return HitTarget::SplitHeaderLeft;
        }
        if layout.split_right_header.contains(x, y) {
            return HitTarget::SplitHeaderRight;
        }
        if let Some(divider) = layout.split_divider {
            if divider.contains(x, y) {
                return HitTarget::SplitDivider;
            }
        }
        return HitTarget::None;
    }

    let top_targets = [
        (layout.sidebar_toggle_btn, HitTarget::SidebarToggle),
        (layout.back_btn, HitTarget::Back),
        (layout.forward_btn, HitTarget::Forward),
        (layout.reload_btn, HitTarget::Reload),
        (layout.home_btn, HitTarget::Home),
        (layout.url_security_btn, HitTarget::UrlSecurity),
        (layout.url_reader_btn, HitTarget::UrlReader),
        (layout.url_bookmark_btn, HitTarget::UrlBookmark),
        (layout.url_box, HitTarget::UrlBox),
        (layout.shield_btn, HitTarget::Shield),
        (layout.zoom_btn, HitTarget::ZoomPill),
        (layout.passwords_btn, HitTarget::Passwords),
        (layout.downloads_btn, HitTarget::Downloads),
        (layout.media_hub_btn, HitTarget::MediaHub),
        (layout.game_mode_btn, HitTarget::GameMode),
        (layout.split_btn, HitTarget::SplitToggle),
        (layout.ram_btn, HitTarget::RamPill),
        (layout.menu_btn, HitTarget::Menu),
        (layout.win_min_btn, HitTarget::WinMin),
        (layout.win_max_btn, HitTarget::WinMax),
        (layout.win_close_btn, HitTarget::WinClose),
    ];
    for (rect, target) in top_targets {
        if rect.contains(x, y) {
            return target;
        }
    }
    if layout.top_bar.contains(x, y) {
        return HitTarget::DragArea;
    }
    if layout.bookmarks_bar.contains(x, y) {
        if layout.bookmarks_bar_overflow.contains(x, y) {
            return HitTarget::BookmarkBarOverflow;
        }
        for &(idx, rect) in &layout.bookmark_bar_items {
            if rect.contains(x, y) {
                return HitTarget::BookmarkBarItem(idx);
            }
        }
        return HitTarget::None;
    }

    if layout.tab_list_clip.contains(x, y) {
        for &(group_id, group_rect) in &layout.tab_group_rects {
            if group_rect.contains(x, y) {
                return HitTarget::TabGroupHeader(group_id);
            }
        }
        for &(tab_id, tab_rect, close_rect) in &layout.tab_rects {
            if close_rect.contains(x, y) {
                return HitTarget::TabClose(tab_id);
            }
            if let Some(&(_, mute_rect)) =
                layout.tab_mute_rects.iter().find(|&&(id, _)| id == tab_id)
            {
                if mute_rect.contains(x, y) {
                    return HitTarget::TabMute(tab_id);
                }
            }
            if tab_rect.contains(x, y) {
                return HitTarget::Tab(tab_id);
            }
        }
    }
    if layout.new_tab_btn.contains(x, y) {
        return HitTarget::NewTab;
    }

    for &(ws_id, ws_rect) in &layout.workspace_rects {
        if ws_rect.contains(x, y) {
            return HitTarget::Workspace(ws_id);
        }
    }
    if layout.settings_btn.contains(x, y) {
        return HitTarget::Settings;
    }

    if layout.split_left_close.contains(x, y) {
        return HitTarget::SplitCloseLeft;
    }
    if layout.split_swap_btn.contains(x, y) {
        return HitTarget::SplitSwap;
    }
    if layout.split_right_close.contains(x, y) {
        return HitTarget::SplitCloseRight;
    }
    if layout.split_left_header.contains(x, y) {
        return HitTarget::SplitHeaderLeft;
    }
    if layout.split_right_header.contains(x, y) {
        return HitTarget::SplitHeaderRight;
    }
    if let Some(divider) = layout.split_divider {
        if divider.contains(x, y) {
            return HitTarget::SplitDivider;
        }
    }

    HitTarget::None
}

/// Converts pointer X during Split View divider drag into a clamped `0.30..=0.70` ratio.
pub fn split_ratio_from_x(layout: &ChromeLayout, x: i32) -> Option<f32> {
    let divider = layout.split_divider?;
    let secondary = layout.secondary_webview?;
    if divider.is_empty() {
        return None;
    }
    let avail_w = layout.primary_webview.w.saturating_add(secondary.w);
    if avail_w <= 0 {
        return None;
    }
    let target_primary_w =
        (x as f64) - (layout.primary_webview.x as f64) - (divider.w as f64) * 0.5;
    let ratio = (target_primary_w / (avail_w as f64)) as f32;
    if !ratio.is_finite() {
        return Some(DEFAULT_SPLIT_RATIO);
    }
    Some(ratio.clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO))
}

/// Computes the exact clamped `tab_scroll_offset` needed to keep `target_tab_id`
/// completely visible inside `layout.tab_list_clip`, using unclipped coordinates
/// (including compact pinned tab widths in Top Tabs mode).
pub fn compute_active_tab_scroll_target(
    layout: &ChromeLayout,
    tab_ids: &[TabId],
    pinned_tab_ids: &[TabId],
    target_tab_id: TabId,
    current_scroll: i32,
    dpi_scale: f32,
) -> i32 {
    compute_active_tab_scroll_target_with_groups(
        layout,
        tab_ids,
        pinned_tab_ids,
        &[],
        &[],
        target_tab_id,
        current_scroll,
        dpi_scale,
    )
}

/// Group-aware variant of [`compute_active_tab_scroll_target`] that computes positions using
/// `build_tab_strip_sequence`, accurately accounting for group headers and hidden collapsed tabs.
#[allow(clippy::too_many_arguments)]
pub fn compute_active_tab_scroll_target_with_groups(
    layout: &ChromeLayout,
    tab_ids: &[TabId],
    pinned_tab_ids: &[TabId],
    tab_groups: &[LayoutTabGroup],
    tab_group_memberships: &[(TabId, u64)],
    target_tab_id: TabId,
    current_scroll: i32,
    dpi_scale: f32,
) -> i32 {
    if layout.max_tab_scroll <= 0 || layout.tab_list_clip.is_empty() {
        return current_scroll.clamp(0, layout.max_tab_scroll);
    }
    let clip = layout.tab_list_clip;
    let seq = build_tab_strip_sequence(
        tab_ids,
        pinned_tab_ids,
        tab_groups,
        tab_group_memberships,
    );
    let (tab_start, tab_end, clip_span) = if layout.is_top_tabs {
        let gap = scale_px(TOP_TAB_GAP_LOGICAL, dpi_scale).max(0) as i64;
        let pinned_w = scale_px(TOP_TAB_PINNED_WIDTH_LOGICAL, dpi_scale).max(1) as i64;
        let min_tab_w = scale_px(TOP_TAB_MIN_WIDTH_LOGICAL, dpi_scale).max(1) as i64;
        let max_tab_w = scale_px(TOP_TAB_MAX_WIDTH_LOGICAL, dpi_scale).max(min_tab_w as i32) as i64;
        let mut fixed_w_total = 0i64;
        let mut normal_count = 0i64;
        for &item in &seq {
            match item {
                TabStripItem::GroupHeader(gid) => {
                    let chip_log = tab_groups
                        .iter()
                        .find(|g| g.id == gid)
                        .map_or(56, top_tab_group_chip_logical_width);
                    fixed_w_total += scale_px(chip_log, dpi_scale).max(1) as i64;
                }
                TabStripItem::Tab(tid) => {
                    if pinned_tab_ids.contains(&tid) {
                        fixed_w_total += pinned_w;
                    } else {
                        normal_count += 1;
                    }
                }
            }
        }
        let total_gaps = (seq.len().saturating_sub(1) as i64) * gap;
        let normal_w = if normal_count == 0 {
            min_tab_w
        } else {
            let rem = (clip.w as i64 - total_gaps - fixed_w_total).max(0);
            let fit = rem / normal_count;
            if fit >= min_tab_w {
                fit.min(max_tab_w)
            } else {
                min_tab_w
            }
        };
        let mut cur = 0i64;
        let mut found = None;
        for &item in &seq {
            match item {
                TabStripItem::GroupHeader(gid) => {
                    let chip_log = tab_groups
                        .iter()
                        .find(|g| g.id == gid)
                        .map_or(56, top_tab_group_chip_logical_width);
                    let w = scale_px(chip_log, dpi_scale).max(1) as i64;
                    cur += w + gap;
                }
                TabStripItem::Tab(tid) => {
                    let w = if pinned_tab_ids.contains(&tid) {
                        pinned_w
                    } else {
                        normal_w
                    };
                    if tid == target_tab_id {
                        found = Some((cur, cur + w));
                        break;
                    }
                    cur += w + gap;
                }
            }
        }
        let Some((s, e)) = found else {
            return current_scroll.clamp(0, layout.max_tab_scroll);
        };
        (s, e, clip.w as i64)
    } else {
        let rail_wide_enough = layout.left_rail.w >= scale_px(130, dpi_scale);
        let group_hdr_h = scale_px(
            if rail_wide_enough {
                GROUP_HEADER_HEIGHT_LOGICAL
            } else {
                GROUP_HEADER_NARROW_HEIGHT_LOGICAL
            },
            dpi_scale,
        )
        .max(1) as i64;
        let row_h = scale_px(TAB_ROW_HEIGHT_LOGICAL, dpi_scale).max(1) as i64;
        let row_gap = scale_px(TAB_ROW_GAP_LOGICAL, dpi_scale).max(0) as i64;
        let mut cur = 0i64;
        let mut found = None;
        for &item in &seq {
            match item {
                TabStripItem::GroupHeader(_) => {
                    cur += group_hdr_h + row_gap;
                }
                TabStripItem::Tab(tid) => {
                    if tid == target_tab_id {
                        found = Some((cur, cur + row_h));
                        break;
                    }
                    cur += row_h + row_gap;
                }
            }
        }
        let Some((s, e)) = found else {
            return current_scroll.clamp(0, layout.max_tab_scroll);
        };
        (s, e, clip.h as i64)
    };

    let cur_scroll = current_scroll.clamp(0, layout.max_tab_scroll) as i64;
    let next = if tab_start < cur_scroll {
        tab_start
    } else if tab_end > cur_scroll + clip_span {
        tab_end - clip_span
    } else {
        cur_scroll
    };
    next.clamp(0, layout.max_tab_scroll as i64) as i32
}

struct TopBarItems {
    sidebar_toggle_btn: Rect,
    back_btn: Rect,
    forward_btn: Rect,
    reload_btn: Rect,
    home_btn: Rect,
    url_box: Rect,
    shield_btn: Rect,
    zoom_btn: Rect,
    passwords_btn: Rect,
    downloads_btn: Rect,
    media_hub_btn: Rect,
    game_mode_btn: Rect,
    split_btn: Rect,
    ram_btn: Rect,
    menu_btn: Rect,
    win_min_btn: Rect,
    win_max_btn: Rect,
    win_close_btn: Rect,
}

#[derive(Clone, Copy)]
enum TopSlotKind {
    SidebarToggle,
    Back,
    Forward,
    Reload,
    Home,
    Shield,
    ZoomPill,
    Passwords,
    Downloads,
    MediaHub,
    GameMode,
    Split,
    Ram,
    Menu,
    WinMin,
    WinMax,
    WinClose,
}

struct TopSlot {
    kind: TopSlotKind,
    is_left: bool,
    width: i32,
    priority: u8,
    full_height: bool,
    active: bool,
}

fn layout_top_bar(top_bar: Rect, dpi_scale: f32, options: &LayoutOptions) -> TopBarItems {
    let mut out = TopBarItems {
        sidebar_toggle_btn: Rect::ZERO,
        back_btn: Rect::ZERO,
        forward_btn: Rect::ZERO,
        reload_btn: Rect::ZERO,
        home_btn: Rect::ZERO,
        url_box: Rect::ZERO,
        shield_btn: Rect::ZERO,
        zoom_btn: Rect::ZERO,
        passwords_btn: Rect::ZERO,
        downloads_btn: Rect::ZERO,
        media_hub_btn: Rect::ZERO,
        game_mode_btn: Rect::ZERO,
        split_btn: Rect::ZERO,
        ram_btn: Rect::ZERO,
        menu_btn: Rect::ZERO,
        win_min_btn: Rect::ZERO,
        win_max_btn: Rect::ZERO,
        win_close_btn: Rect::ZERO,
    };
    if top_bar.is_empty() {
        return out;
    }

    let w = top_bar.w;
    let sq = scale_px(28, dpi_scale);
    let shield_w = scale_px(58, dpi_scale);
    let zoom_w = scale_px(44, dpi_scale);
    let ram_w = scale_px(58, dpi_scale);
    let win_w = scale_px(34, dpi_scale);

    // Order in slots: left cluster left-to-right, then right cluster right-to-left.
    let mut slots = [
        TopSlot {
            kind: TopSlotKind::SidebarToggle,
            is_left: true,
            width: sq,
            priority: 1,
            full_height: false,
            active: true,
        },
        TopSlot {
            kind: TopSlotKind::Back,
            is_left: true,
            width: sq,
            priority: 5,
            full_height: false,
            active: true,
        },
        TopSlot {
            kind: TopSlotKind::Forward,
            is_left: true,
            width: sq,
            priority: 7,
            full_height: false,
            active: true,
        },
        TopSlot {
            kind: TopSlotKind::Reload,
            is_left: true,
            width: sq,
            priority: 6,
            full_height: false,
            active: true,
        },
        TopSlot {
            kind: TopSlotKind::Home,
            is_left: true,
            width: sq,
            priority: 11,
            full_height: false,
            active: options.show_home_button,
        },
        TopSlot {
            kind: TopSlotKind::WinClose,
            is_left: false,
            width: win_w,
            priority: 0,
            full_height: true,
            active: true,
        },
        TopSlot {
            kind: TopSlotKind::WinMax,
            is_left: false,
            width: win_w,
            priority: 2,
            full_height: true,
            active: true,
        },
        TopSlot {
            kind: TopSlotKind::WinMin,
            is_left: false,
            width: win_w,
            priority: 3,
            full_height: true,
            active: true,
        },
        TopSlot {
            kind: TopSlotKind::Menu,
            is_left: false,
            width: sq,
            priority: 4,
            full_height: false,
            active: true,
        },
        TopSlot {
            kind: TopSlotKind::Ram,
            is_left: false,
            width: ram_w,
            priority: 10,
            full_height: false,
            active: options.show_ram_pill,
        },
        TopSlot {
            kind: TopSlotKind::Split,
            is_left: false,
            width: sq,
            priority: 9,
            full_height: false,
            active: true,
        },
        TopSlot {
            kind: TopSlotKind::GameMode,
            is_left: false,
            width: sq,
            priority: 15,
            full_height: false,
            active: options.show_game_mode_btn,
        },
        TopSlot {
            kind: TopSlotKind::Downloads,
            is_left: false,
            width: sq,
            priority: 14,
            full_height: false,
            active: options.show_downloads_btn,
        },
        TopSlot {
            kind: TopSlotKind::MediaHub,
            is_left: false,
            width: sq,
            priority: 13,
            full_height: false,
            active: options.show_media_hub,
        },
        TopSlot {
            kind: TopSlotKind::Passwords,
            is_left: false,
            width: sq,
            priority: 12,
            full_height: false,
            active: options.show_passwords_btn,
        },
        TopSlot {
            kind: TopSlotKind::ZoomPill,
            is_left: false,
            width: zoom_w,
            priority: 13,
            full_height: false,
            active: options.show_zoom_pill,
        },
        TopSlot {
            kind: TopSlotKind::Shield,
            is_left: false,
            width: shield_w,
            priority: 8,
            full_height: false,
            active: true,
        },
    ];

    let mut pad = scale_px(6, dpi_scale);
    let mut gap = scale_px(4, dpi_scale);
    let mut url_margin = scale_px(8, dpi_scale);
    let min_url_reserve = scale_px(110, dpi_scale);
    let fallback_url_min = scale_px(60, dpi_scale);

    // Phase 1: Check if all 11 buttons + generous URL box fit at full size.
    // Phase 2: If tight, use compact spacing and shed secondary convenience pills (priority >= 4)
    // before collapsing `url_box` below `min_url_reserve` (`110` logical px).
    if required_top_bar_width(&slots, pad, gap) + 2 * url_margin + min_url_reserve > w {
        pad = scale_px(4, dpi_scale).min(w / 8);
        gap = scale_px(2, dpi_scale).min(w / 16);
        url_margin = scale_px(4, dpi_scale).min(w / 16);

        while required_top_bar_width(&slots, pad, gap) + 2 * url_margin + min_url_reserve > w {
            if let Some(victim) = slots
                .iter_mut()
                .filter(|s| s.active && s.priority >= 4)
                .max_by_key(|s| s.priority)
            {
                victim.active = false;
            } else {
                break;
            }
        }
    }

    // Phase 3: If core buttons (`priority < 4`) still exceed `w` (ultra-narrow windows),
    // shed remaining non-close controls in reverse priority, keeping `WinClose` always active.
    while required_top_bar_width(&slots, pad, gap) > w {
        if let Some(victim) = slots
            .iter_mut()
            .filter(|s| s.active && s.priority > 0)
            .max_by_key(|s| s.priority)
        {
            victim.active = false;
        } else {
            break;
        }
    }

    // Keep `WinClose` reachable at any non-empty window width (`w >= 1`).
    if let Some(close_slot) = slots
        .iter_mut()
        .find(|s| matches!(s.kind, TopSlotKind::WinClose) && s.active)
    {
        close_slot.width = close_slot.width.min(w).max(1);
    }

    let btn_h = scale_px(26, dpi_scale).min(top_bar.h);
    let btn_y = top_bar.y + (top_bar.h - btn_h) / 2;

    let mut left_x = top_bar.x + pad;
    // Flush `WinClose` at `top_bar.right()` (no dead right-edge strip, preserving Fitts's law).
    let mut right_x = top_bar.right();
    let mut left_count = 0usize;
    let mut right_count = 0usize;
    let mut prev_right_full_height = false;

    for slot in &slots {
        if !slot.active {
            continue;
        }
        let item_y = if slot.full_height { top_bar.y } else { btn_y };
        let item_h = if slot.full_height { top_bar.h } else { btn_h };
        let rect = if slot.is_left {
            if left_count > 0 {
                left_x += gap;
            }
            left_count += 1;
            let r = Rect::new(left_x, item_y, slot.width, item_h);
            left_x = r.right();
            r
        } else {
            // Keep consecutive full-height window caption buttons flush with zero HTCAPTION seams.
            if right_count > 0 && !(slot.full_height && prev_right_full_height) {
                right_x -= gap;
            }
            prev_right_full_height = slot.full_height;
            right_count += 1;
            let r = Rect::new(right_x - slot.width, item_y, slot.width, item_h);
            right_x = r.x;
            r
        };

        match slot.kind {
            TopSlotKind::SidebarToggle => out.sidebar_toggle_btn = rect,
            TopSlotKind::Back => out.back_btn = rect,
            TopSlotKind::Forward => out.forward_btn = rect,
            TopSlotKind::Reload => out.reload_btn = rect,
            TopSlotKind::Home => out.home_btn = rect,
            TopSlotKind::Shield => out.shield_btn = rect,
            TopSlotKind::ZoomPill => out.zoom_btn = rect,
            TopSlotKind::Passwords => out.passwords_btn = rect,
            TopSlotKind::Downloads => out.downloads_btn = rect,
            TopSlotKind::MediaHub => out.media_hub_btn = rect,
            TopSlotKind::GameMode => out.game_mode_btn = rect,
            TopSlotKind::Split => out.split_btn = rect,
            TopSlotKind::Ram => out.ram_btn = rect,
            TopSlotKind::Menu => out.menu_btn = rect,
            TopSlotKind::WinMin => out.win_min_btn = rect,
            TopSlotKind::WinMax => out.win_max_btn = rect,
            TopSlotKind::WinClose => out.win_close_btn = rect,
        }
    }

    let left_end = if left_count > 0 { left_x } else { top_bar.x };
    let right_start = if right_count > 0 {
        right_x
    } else {
        top_bar.right()
    };
    let remaining = right_start - left_end;
    let avail = (remaining - 2 * url_margin).max(0);
    if avail >= fallback_url_min {
        let max_url_w = scale_px(URL_MAX_WIDTH_LOGICAL, dpi_scale);
        let url_w = avail.min(max_url_w);
        let url_x = left_end + url_margin + (avail - url_w) / 2;
        out.url_box = Rect::new(url_x, btn_y, url_w, btn_h);
    }

    out
}

fn required_top_bar_width(slots: &[TopSlot], pad: i32, gap: i32) -> i32 {
    let mut left_w = 0i64;
    let mut left_n = 0i64;
    let mut right_w = 0i64;
    let mut right_n = 0i64;
    let mut right_gaps = 0i64;
    let mut prev_right_full = false;
    for s in slots.iter().filter(|s| s.active) {
        if s.is_left {
            left_w += s.width as i64;
            left_n += 1;
        } else {
            if right_n > 0 && !(s.full_height && prev_right_full) {
                right_gaps += 1;
            }
            prev_right_full = s.full_height;
            right_w += s.width as i64;
            right_n += 1;
        }
    }
    if left_n == 0 && right_n == 0 {
        return 0;
    }
    let mut total = 0i64;
    if left_n > 0 {
        total += pad as i64 + left_w + (left_n - 1) * (gap as i64);
    }
    if right_n > 0 {
        total += right_w + right_gaps * (gap as i64);
    }
    if left_n > 0 && right_n > 0 {
        total += gap as i64;
    }
    total.clamp(0, i32::MAX as i64) as i32
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TabStripItem {
    GroupHeader(u64),
    Tab(TabId),
}

fn build_tab_strip_sequence(
    tab_ids: &[TabId],
    pinned_tab_ids: &[TabId],
    tab_groups: &[LayoutTabGroup],
    tab_group_memberships: &[(TabId, u64)],
) -> Vec<TabStripItem> {
    if tab_groups.is_empty() {
        return tab_ids.iter().copied().map(TabStripItem::Tab).collect();
    }
    let mut seq = Vec::with_capacity(tab_ids.len() + tab_groups.len());
    for &tid in tab_ids {
        if pinned_tab_ids.contains(&tid) {
            seq.push(TabStripItem::Tab(tid));
        }
    }
    let mut emitted_groups = Vec::with_capacity(tab_groups.len());
    for &tid in tab_ids {
        if pinned_tab_ids.contains(&tid) {
            continue;
        }
        let gid_opt = tab_group_memberships
            .iter()
            .find(|&&(id, _)| id == tid)
            .map(|&(_, gid)| gid)
            .filter(|gid| tab_groups.iter().any(|g| g.id == *gid));
        if let Some(gid) = gid_opt {
            if emitted_groups.contains(&gid) {
                continue;
            }
            emitted_groups.push(gid);
            seq.push(TabStripItem::GroupHeader(gid));
            let collapsed = tab_groups
                .iter()
                .find(|g| g.id == gid)
                .is_some_and(|g| g.collapsed);
            if !collapsed {
                for &member_tid in tab_ids {
                    if pinned_tab_ids.contains(&member_tid) {
                        continue;
                    }
                    if tab_group_memberships
                        .iter()
                        .any(|&(id, mg)| id == member_tid && mg == gid)
                    {
                        seq.push(TabStripItem::Tab(member_tid));
                    }
                }
            }
        } else {
            seq.push(TabStripItem::Tab(tid));
        }
    }
    seq
}

fn top_tab_group_chip_logical_width(group: &LayoutTabGroup) -> i32 {
    let base_chars = group.name.trim().chars().count().clamp(1, 16) as i32;
    let extra = if group.collapsed { 26 } else { 14 };
    (22 + (base_chars * 13 + 1) / 2 + extra).clamp(48, 128)
}

struct TopTabStripItems {
    win_min_btn: Rect,
    win_max_btn: Rect,
    win_close_btn: Rect,
    tab_list_clip: Rect,
    tab_rects: Vec<(TabId, Rect, Rect)>,
    tab_mute_rects: Vec<(TabId, Rect)>,
    tab_group_rects: Vec<(u64, Rect)>,
    new_tab_btn: Rect,
    max_tab_scroll: i32,
}

#[allow(clippy::too_many_arguments)]
fn layout_top_tab_strip(
    strip: Rect,
    dpi_scale: f32,
    tab_ids: &[TabId],
    tab_scroll_offset: i32,
    audio_tab_ids: &[TabId],
    pinned_tab_ids: &[TabId],
    tab_groups: &[LayoutTabGroup],
    tab_group_memberships: &[(TabId, u64)],
) -> TopTabStripItems {
    let mut out = TopTabStripItems {
        win_min_btn: Rect::ZERO,
        win_max_btn: Rect::ZERO,
        win_close_btn: Rect::ZERO,
        tab_list_clip: Rect::ZERO,
        tab_rects: Vec::with_capacity(tab_ids.len()),
        tab_mute_rects: Vec::with_capacity(audio_tab_ids.len()),
        tab_group_rects: Vec::with_capacity(tab_groups.len()),
        new_tab_btn: Rect::ZERO,
        max_tab_scroll: 0,
    };
    if strip.is_empty() {
        for &tid in tab_ids {
            out.tab_rects.push((tid, Rect::ZERO, Rect::ZERO));
        }
        return out;
    }

    let win_w = scale_px(34, dpi_scale);
    let mut right_x = strip.right();
    if strip.w >= win_w {
        out.win_close_btn = Rect::new(right_x - win_w, strip.y, win_w, strip.h);
        right_x = out.win_close_btn.x;
    } else {
        let clamped_w = strip.w.max(1);
        out.win_close_btn = Rect::new(strip.right() - clamped_w, strip.y, clamped_w, strip.h);
        right_x = out.win_close_btn.x;
    }
    if right_x - strip.x >= win_w {
        out.win_max_btn = Rect::new(right_x - win_w, strip.y, win_w, strip.h);
        right_x = out.win_max_btn.x;
    }
    if right_x - strip.x >= win_w {
        out.win_min_btn = Rect::new(right_x - win_w, strip.y, win_w, strip.h);
        right_x = out.win_min_btn.x;
    }

    let pad = scale_px(6, dpi_scale).min((right_x - strip.x) / 4).max(0);
    let gap = scale_px(TOP_TAB_GAP_LOGICAL, dpi_scale);
    let new_tab_sz = scale_px(TOP_TAB_NEW_BTN_SIZE_LOGICAL, dpi_scale);
    let strip_left = strip.x + pad;
    let strip_right = (right_x - pad).max(strip_left);
    let max_strip_w = (strip_right - strip_left).max(0);
    let drag_reserve = if max_strip_w >= scale_px(260, dpi_scale) {
        scale_px(48, dpi_scale)
    } else {
        0
    };
    let tabs_area_total = (max_strip_w - drag_reserve).max(0);

    let btn_h = new_tab_sz.min(strip.h);
    let btn_y = strip.y + (strip.h - btn_h) / 2;

    if tab_ids.is_empty() {
        if tabs_area_total >= new_tab_sz {
            out.new_tab_btn = Rect::new(strip_left, btn_y, new_tab_sz, btn_h);
        }
        return out;
    }

    let reserve_plus = if tabs_area_total >= new_tab_sz {
        new_tab_sz + gap
    } else {
        0
    };
    let avail_for_tabs = (tabs_area_total - reserve_plus).max(0);
    let tab_h = scale_px(TOP_TAB_HEIGHT_LOGICAL, dpi_scale).min(strip.h);
    let tab_y = strip.bottom() - tab_h;
    let min_tab_w = scale_px(TOP_TAB_MIN_WIDTH_LOGICAL, dpi_scale).max(1);
    let max_tab_w = scale_px(TOP_TAB_MAX_WIDTH_LOGICAL, dpi_scale).max(min_tab_w);
    let pinned_w = scale_px(TOP_TAB_PINNED_WIDTH_LOGICAL, dpi_scale).max(1);

    let seq = build_tab_strip_sequence(
        tab_ids,
        pinned_tab_ids,
        tab_groups,
        tab_group_memberships,
    );
    let mut fixed_w_total = 0i64;
    let mut normal_count = 0i64;
    for &item in &seq {
        match item {
            TabStripItem::GroupHeader(gid) => {
                let chip_log = tab_groups
                    .iter()
                    .find(|g| g.id == gid)
                    .map_or(56, top_tab_group_chip_logical_width);
                fixed_w_total += scale_px(chip_log, dpi_scale).max(1) as i64;
            }
            TabStripItem::Tab(tid) => {
                if pinned_tab_ids.contains(&tid) {
                    fixed_w_total += pinned_w as i64;
                } else {
                    normal_count += 1;
                }
            }
        }
    }
    let total_gaps = (seq.len().saturating_sub(1) as i64) * (gap as i64);

    let (normal_tab_w, total_content_w, clip_w) = if normal_count == 0 {
        let total = fixed_w_total + total_gaps;
        (min_tab_w, total, (total as i32).min(avail_for_tabs))
    } else {
        let rem_for_normal = (avail_for_tabs as i64 - total_gaps - fixed_w_total).max(0);
        let fit_normal_w = rem_for_normal / normal_count;
        if fit_normal_w >= min_tab_w as i64 {
            let w = fit_normal_w.min(max_tab_w as i64) as i32;
            let total = fixed_w_total + normal_count * (w as i64) + total_gaps;
            (w, total, (total as i32).min(avail_for_tabs))
        } else {
            let total = fixed_w_total + normal_count * (min_tab_w as i64) + total_gaps;
            (min_tab_w, total, avail_for_tabs)
        }
    };

    out.tab_list_clip = if clip_w > 0 && tab_h > 0 {
        Rect::new(strip_left, tab_y, clip_w, tab_h)
    } else {
        Rect::ZERO
    };

    out.max_tab_scroll = if out.tab_list_clip.is_empty() {
        0
    } else {
        (total_content_w - (out.tab_list_clip.w as i64))
            .max(0)
            .min(i32::MAX as i64) as i32
    };
    let scroll = tab_scroll_offset.clamp(0, out.max_tab_scroll) as i64;

    let close_sz = scale_px(16, dpi_scale);
    let close_pad = scale_px(6, dpi_scale);
    let mute_sz = scale_px(MUTE_BTN_SIZE_LOGICAL, dpi_scale).max(12);
    let mute_compact_sz = scale_px(13, dpi_scale).max(10);
    let mute_gap = scale_px(2, dpi_scale);

    for &tid in tab_ids {
        out.tab_rects.push((tid, Rect::ZERO, Rect::ZERO));
    }

    let group_chip_h = (tab_h - scale_px(4, dpi_scale)).max(1);
    let group_chip_y = tab_y + (tab_h - group_chip_h) / 2;

    let mut cur_x = (out.tab_list_clip.x as i64) - scroll;
    for item in seq {
        match item {
            TabStripItem::GroupHeader(gid) => {
                let chip_log = tab_groups
                    .iter()
                    .find(|g| g.id == gid)
                    .map_or(56, top_tab_group_chip_logical_width);
                let chip_w = scale_px(chip_log, dpi_scale).max(1);
                let raw_x = cur_x;
                cur_x += (chip_w as i64) + (gap as i64);
                let gr = clip_horizontal(
                    out.tab_list_clip,
                    raw_x,
                    group_chip_y,
                    chip_w,
                    group_chip_h,
                );
                if !gr.is_empty() {
                    out.tab_group_rects.push((gid, gr));
                }
            }
            TabStripItem::Tab(tab_id) => {
                let is_pinned = pinned_tab_ids.contains(&tab_id);
                let tab_w = if is_pinned { pinned_w } else { normal_tab_w };
                let raw_x = cur_x;
                cur_x += (tab_w as i64) + (gap as i64);
                let tab_rect = clip_horizontal(out.tab_list_clip, raw_x, tab_y, tab_w, tab_h);
                let close_rect = if !is_pinned
                    && !tab_rect.is_empty()
                    && tab_w >= close_sz + 2 * close_pad
                    && tab_h >= close_sz
                {
                    let raw_close_x = raw_x + (tab_w - close_pad - close_sz) as i64;
                    let close_y = tab_y + (tab_h - close_sz) / 2;
                    clip_horizontal(tab_rect, raw_close_x, close_y, close_sz, close_sz)
                } else {
                    Rect::ZERO
                };
                if !tab_rect.is_empty() && audio_tab_ids.contains(&tab_id) {
                    if is_pinned && tab_w >= mute_compact_sz && tab_h >= mute_compact_sz {
                        let raw_mute_x = raw_x + (tab_w - mute_compact_sz) as i64;
                        let mute_rect = clip_horizontal(
                            tab_rect,
                            raw_mute_x,
                            tab_y,
                            mute_compact_sz,
                            mute_compact_sz,
                        );
                        if !mute_rect.is_empty() {
                            out.tab_mute_rects.push((tab_id, mute_rect));
                        }
                    } else if tab_h >= mute_sz {
                        let raw_mute_right = if !close_rect.is_empty() {
                            raw_x + (tab_w - close_pad - close_sz - mute_gap) as i64
                        } else {
                            raw_x + (tab_w - close_pad) as i64
                        };
                        let raw_mute_x = raw_mute_right - mute_sz as i64;
                        if raw_mute_x >= raw_x + scale_px(24, dpi_scale) as i64 {
                            let mute_y = tab_y + (tab_h - mute_sz) / 2;
                            let mute_rect =
                                clip_horizontal(tab_rect, raw_mute_x, mute_y, mute_sz, mute_sz);
                            if !mute_rect.is_empty() {
                                out.tab_mute_rects.push((tab_id, mute_rect));
                            }
                        }
                    }
                }
                if let Some(slot) = out.tab_rects.iter_mut().find(|(id, _, _)| *id == tab_id) {
                    *slot = (tab_id, tab_rect, close_rect);
                }
            }
        }
    }

    if reserve_plus > 0 {
        let plus_x = if out.tab_list_clip.is_empty() {
            strip_left
        } else {
            out.tab_list_clip.right() + gap
        };
        if plus_x + new_tab_sz <= right_x {
            out.new_tab_btn = Rect::new(plus_x, btn_y, new_tab_sz, btn_h);
        }
    }

    out
}

struct TopModeToolbarItems {
    back_btn: Rect,
    forward_btn: Rect,
    reload_btn: Rect,
    home_btn: Rect,
    url_box: Rect,
    shield_btn: Rect,
    zoom_btn: Rect,
    passwords_btn: Rect,
    downloads_btn: Rect,
    media_hub_btn: Rect,
    game_mode_btn: Rect,
    split_btn: Rect,
    ram_btn: Rect,
    settings_btn: Rect,
    menu_btn: Rect,
    workspace_rects: Vec<(WorkspaceId, Rect)>,
}

#[derive(Clone, Copy)]
enum ToolbarSlotKind {
    Back,
    Forward,
    Reload,
    Home,
    Menu,
    Settings,
    Ram,
    Split,
    GameMode,
    Downloads,
    MediaHub,
    Passwords,
    ZoomPill,
    Shield,
    Workspace(usize),
}

struct ToolbarSlot {
    kind: ToolbarSlotKind,
    is_left: bool,
    width: i32,
    priority: u16,
    active: bool,
}

fn layout_top_mode_toolbar(
    top_bar: Rect,
    dpi_scale: f32,
    workspace_ids: &[WorkspaceId],
    options: &LayoutOptions,
) -> TopModeToolbarItems {
    let mut out = TopModeToolbarItems {
        back_btn: Rect::ZERO,
        forward_btn: Rect::ZERO,
        reload_btn: Rect::ZERO,
        home_btn: Rect::ZERO,
        url_box: Rect::ZERO,
        shield_btn: Rect::ZERO,
        zoom_btn: Rect::ZERO,
        passwords_btn: Rect::ZERO,
        downloads_btn: Rect::ZERO,
        media_hub_btn: Rect::ZERO,
        game_mode_btn: Rect::ZERO,
        split_btn: Rect::ZERO,
        ram_btn: Rect::ZERO,
        settings_btn: Rect::ZERO,
        menu_btn: Rect::ZERO,
        workspace_rects: vec![(0, Rect::ZERO); workspace_ids.len()],
    };
    for (i, &wid) in workspace_ids.iter().enumerate() {
        out.workspace_rects[i].0 = wid;
    }
    if top_bar.is_empty() {
        return out;
    }

    let w = top_bar.w;
    let sq = scale_px(28, dpi_scale);
    let ws_sz = scale_px(26, dpi_scale);
    let shield_w = scale_px(58, dpi_scale);
    let zoom_w = scale_px(44, dpi_scale);
    let ram_w = scale_px(58, dpi_scale);

    // Order: left cluster left-to-right, right cluster right-to-left.
    // Visually left-to-right on right: [workspaces...] [shield] [zoom?] [passwords?] [downloads?] [game?] [split] [ram?] [settings] [menu]
    let slot_cap = 14 + if options.show_workspaces { workspace_ids.len() } else { 0 };
    let mut slots = Vec::with_capacity(slot_cap);
    slots.extend([
        ToolbarSlot {
            kind: ToolbarSlotKind::Back,
            is_left: true,
            width: sq,
            priority: 5,
            active: true,
        },
        ToolbarSlot {
            kind: ToolbarSlotKind::Forward,
            is_left: true,
            width: sq,
            priority: 8,
            active: true,
        },
        ToolbarSlot {
            kind: ToolbarSlotKind::Reload,
            is_left: true,
            width: sq,
            priority: 6,
            active: true,
        },
        ToolbarSlot {
            kind: ToolbarSlotKind::Home,
            is_left: true,
            width: sq,
            priority: 12,
            active: options.show_home_button,
        },
        ToolbarSlot {
            kind: ToolbarSlotKind::Menu,
            is_left: false,
            width: sq,
            priority: 4,
            active: true,
        },
        ToolbarSlot {
            kind: ToolbarSlotKind::Settings,
            is_left: false,
            width: sq,
            priority: 7,
            active: true,
        },
        ToolbarSlot {
            kind: ToolbarSlotKind::Ram,
            is_left: false,
            width: ram_w,
            priority: 11,
            active: options.show_ram_pill,
        },
        ToolbarSlot {
            kind: ToolbarSlotKind::Split,
            is_left: false,
            width: sq,
            priority: 10,
            active: true,
        },
        ToolbarSlot {
            kind: ToolbarSlotKind::GameMode,
            is_left: false,
            width: sq,
            priority: 16,
            active: options.show_game_mode_btn,
        },
        ToolbarSlot {
            kind: ToolbarSlotKind::Downloads,
            is_left: false,
            width: sq,
            priority: 15,
            active: options.show_downloads_btn,
        },
        ToolbarSlot {
            kind: ToolbarSlotKind::MediaHub,
            is_left: false,
            width: sq,
            priority: 14,
            active: options.show_media_hub,
        },
        ToolbarSlot {
            kind: ToolbarSlotKind::Passwords,
            is_left: false,
            width: sq,
            priority: 13,
            active: options.show_passwords_btn,
        },
        ToolbarSlot {
            kind: ToolbarSlotKind::ZoomPill,
            is_left: false,
            width: zoom_w,
            priority: 14,
            active: options.show_zoom_pill,
        },
        ToolbarSlot {
            kind: ToolbarSlotKind::Shield,
            is_left: false,
            width: shield_w,
            priority: 9,
            active: true,
        },
    ]);
    if options.show_workspaces {
        // Push in reverse visual order because right cluster lays out right-to-left.
        for idx in (0..workspace_ids.len()).rev() {
            slots.push(ToolbarSlot {
                kind: ToolbarSlotKind::Workspace(idx),
                is_left: false,
                width: ws_sz,
                priority: 20u16.saturating_add(idx as u16),
                active: true,
            });
        }
    }

    let mut pad = scale_px(6, dpi_scale);
    let mut gap = scale_px(4, dpi_scale);
    let mut url_margin = scale_px(8, dpi_scale);
    let min_url_reserve = scale_px(110, dpi_scale);
    let fallback_url_min = scale_px(60, dpi_scale);

    let req_w = |sl: &[ToolbarSlot], p: i32, g: i32| -> i32 {
        let mut lw = 0i64;
        let mut ln = 0i64;
        let mut rw = 0i64;
        let mut rn = 0i64;
        for s in sl.iter().filter(|s| s.active) {
            if s.is_left {
                lw += s.width as i64;
                ln += 1;
            } else {
                rw += s.width as i64;
                rn += 1;
            }
        }
        if ln == 0 && rn == 0 {
            return 0;
        }
        let mut total = (p as i64) * 2;
        if ln > 0 {
            total += lw + (ln - 1) * (g as i64);
        }
        if rn > 0 {
            total += rw + (rn - 1) * (g as i64);
        }
        if ln > 0 && rn > 0 {
            total += g as i64;
        }
        total.clamp(0, i32::MAX as i64) as i32
    };

    if req_w(&slots, pad, gap) + 2 * url_margin + min_url_reserve > w {
        pad = scale_px(4, dpi_scale).min(w / 8);
        gap = scale_px(2, dpi_scale).min(w / 16);
        url_margin = scale_px(4, dpi_scale).min(w / 16);

        while req_w(&slots, pad, gap) + 2 * url_margin + min_url_reserve > w {
            if let Some(victim) = slots
                .iter_mut()
                .filter(|s| s.active && s.priority >= 5)
                .max_by_key(|s| s.priority)
            {
                victim.active = false;
            } else {
                break;
            }
        }
    }

    while req_w(&slots, pad, gap) > w {
        if let Some(victim) = slots
            .iter_mut()
            .filter(|s| s.active)
            .max_by_key(|s| s.priority)
        {
            victim.active = false;
        } else {
            break;
        }
    }

    let btn_h = scale_px(28, dpi_scale).min(top_bar.h);
    let btn_y = top_bar.y + (top_bar.h - btn_h) / 2;
    let ws_h = ws_sz.min(top_bar.h);
    let ws_y = top_bar.y + (top_bar.h - ws_h) / 2;

    let mut left_x = top_bar.x + pad;
    let mut right_x = top_bar.right() - pad;
    let mut left_count = 0usize;
    let mut right_count = 0usize;

    for slot in &slots {
        if !slot.active {
            continue;
        }
        let is_ws = matches!(slot.kind, ToolbarSlotKind::Workspace(_));
        let item_y = if is_ws { ws_y } else { btn_y };
        let item_h = if is_ws { ws_h } else { btn_h };
        let rect = if slot.is_left {
            if left_count > 0 {
                left_x += gap;
            }
            left_count += 1;
            let r = Rect::new(left_x, item_y, slot.width, item_h);
            left_x = r.right();
            r
        } else {
            if right_count > 0 {
                right_x -= gap;
            }
            right_count += 1;
            let r = Rect::new(right_x - slot.width, item_y, slot.width, item_h);
            right_x = r.x;
            r
        };

        match slot.kind {
            ToolbarSlotKind::Back => out.back_btn = rect,
            ToolbarSlotKind::Forward => out.forward_btn = rect,
            ToolbarSlotKind::Reload => out.reload_btn = rect,
            ToolbarSlotKind::Home => out.home_btn = rect,
            ToolbarSlotKind::Menu => out.menu_btn = rect,
            ToolbarSlotKind::Settings => out.settings_btn = rect,
            ToolbarSlotKind::Ram => out.ram_btn = rect,
            ToolbarSlotKind::Split => out.split_btn = rect,
            ToolbarSlotKind::GameMode => out.game_mode_btn = rect,
            ToolbarSlotKind::Downloads => out.downloads_btn = rect,
            ToolbarSlotKind::MediaHub => out.media_hub_btn = rect,
            ToolbarSlotKind::Passwords => out.passwords_btn = rect,
            ToolbarSlotKind::ZoomPill => out.zoom_btn = rect,
            ToolbarSlotKind::Shield => out.shield_btn = rect,
            ToolbarSlotKind::Workspace(idx) => {
                if let Some(entry) = out.workspace_rects.get_mut(idx) {
                    entry.1 = rect;
                }
            }
        }
    }

    let left_end = if left_count > 0 {
        left_x
    } else {
        top_bar.x + pad
    };
    let right_start = if right_count > 0 {
        right_x
    } else {
        top_bar.right() - pad
    };
    let remaining = right_start - left_end;
    let avail = (remaining - 2 * url_margin).max(0);
    if avail >= fallback_url_min {
        let url_x = left_end + url_margin;
        out.url_box = Rect::new(url_x, btn_y, avail, btn_h);
    }

    out
}

fn clip_horizontal(clip: Rect, raw_x: i64, item_y: i32, item_w: i32, item_h: i32) -> Rect {
    if clip.is_empty() || item_w <= 0 || item_h <= 0 {
        return Rect::ZERO;
    }
    let vis_left = raw_x.max(clip.x as i64);
    let vis_right = (raw_x + item_w as i64).min(clip.right() as i64);
    if vis_right <= vis_left {
        return Rect::ZERO;
    }
    Rect::new(
        vis_left as i32,
        item_y,
        (vis_right - vis_left) as i32,
        item_h,
    )
}

struct LeftRailItems {
    tab_list_clip: Rect,
    tab_rects: Vec<(TabId, Rect, Rect)>,
    tab_mute_rects: Vec<(TabId, Rect)>,
    tab_group_rects: Vec<(u64, Rect)>,
    new_tab_btn: Rect,
    workspace_rects: Vec<(WorkspaceId, Rect)>,
    settings_btn: Rect,
    max_tab_scroll: i32,
}

#[allow(clippy::too_many_arguments)]
fn layout_left_rail(
    left_rail: Rect,
    dpi_scale: f32,
    _sidebar_expanded: bool,
    rail_logical_w: i32,
    tab_ids: &[TabId],
    tab_scroll_offset: i32,
    workspace_ids: &[WorkspaceId],
    show_workspaces: bool,
    audio_tab_ids: &[TabId],
    pinned_tab_ids: &[TabId],
    tab_groups: &[LayoutTabGroup],
    tab_group_memberships: &[(TabId, u64)],
) -> LeftRailItems {
    // Gate solely on geometry to match `paint()` (`sidebar_w >= 130`) on the exact same animation frame.
    let rail_wide_enough = rail_logical_w >= 130;
    let mut out = LeftRailItems {
        tab_list_clip: Rect::ZERO,
        tab_rects: Vec::with_capacity(tab_ids.len()),
        tab_mute_rects: Vec::with_capacity(audio_tab_ids.len()),
        tab_group_rects: Vec::with_capacity(tab_groups.len()),
        new_tab_btn: Rect::ZERO,
        workspace_rects: Vec::with_capacity(workspace_ids.len()),
        settings_btn: Rect::ZERO,
        max_tab_scroll: 0,
    };

    if left_rail.is_empty() {
        return out;
    }

    let rail_pad = scale_px(6, dpi_scale).min(left_rail.w / 4);
    let content_x = left_rail.x + rail_pad;
    let content_w = (left_rail.w - 2 * rail_pad).max(0);
    let avail_top = left_rail.y + rail_pad;
    let avail_bottom = left_rail.bottom() - rail_pad;

    if content_w <= 0 || avail_bottom <= avail_top {
        for &tid in tab_ids {
            out.tab_rects.push((tid, Rect::ZERO, Rect::ZERO));
        }
        for &wid in workspace_ids {
            out.workspace_rects.push((wid, Rect::ZERO));
        }
        return out;
    }

    let ws_gap = scale_px(4, dpi_scale);
    let settings_h = scale_px(30, dpi_scale);
    let row_h = scale_px(TAB_ROW_HEIGHT_LOGICAL, dpi_scale);
    let row_gap = scale_px(TAB_ROW_GAP_LOGICAL, dpi_scale);
    let mut cursor_bottom = avail_bottom;

    if cursor_bottom - avail_top >= settings_h {
        out.settings_btn = Rect::new(content_x, cursor_bottom - settings_h, content_w, settings_h);
        cursor_bottom = out.settings_btn.y - ws_gap;
    }

    let avail_above_settings = (cursor_bottom - avail_top).max(0);
    // Cap workspace area when tabs are present so workspaces never starve `tab_list_clip`.
    let max_ws_budget = if !tab_ids.is_empty() && avail_above_settings >= row_h * 2 {
        (avail_above_settings * 2) / 5
    } else if !tab_ids.is_empty() && avail_above_settings > row_h + ws_gap {
        avail_above_settings - row_h - ws_gap
    } else {
        avail_above_settings
    };

    if show_workspaces && !workspace_ids.is_empty() && max_ws_budget > 0 {
        if rail_wide_enough {
            let min_pill_w = scale_px(50, dpi_scale).max(1);
            let cols = ((content_w + ws_gap) / (min_pill_w + ws_gap)).clamp(1, 3) as usize;
            let pill_w = ((content_w - ((cols as i32) - 1) * ws_gap) / (cols as i32)).max(1);
            let ws_h = scale_px(26, dpi_scale);
            let total_rows = workspace_ids.len().div_ceil(cols);
            let max_rows = max_fitting_rows(max_ws_budget, ws_h, ws_gap);
            let rows_to_place = total_rows.min(max_rows);
            if rows_to_place > 0 {
                let block_h = (rows_to_place as i32) * ws_h + ((rows_to_place as i32) - 1) * ws_gap;
                let block_top = cursor_bottom - block_h;
                for (idx, &wid) in workspace_ids.iter().enumerate() {
                    let row = idx / cols;
                    if row >= rows_to_place {
                        out.workspace_rects.push((wid, Rect::ZERO));
                        continue;
                    }
                    let col = idx % cols;
                    let rx = content_x + (col as i32) * (pill_w + ws_gap);
                    let ry = block_top + (row as i32) * (ws_h + ws_gap);
                    out.workspace_rects
                        .push((wid, Rect::new(rx, ry, pill_w, ws_h)));
                }
                cursor_bottom = block_top - ws_gap;
            }
        } else {
            let ws_h = scale_px(28, dpi_scale);
            let max_items = max_fitting_rows(max_ws_budget, ws_h, ws_gap);
            let count = workspace_ids.len().min(max_items);
            if count > 0 {
                let block_h = (count as i32) * ws_h + ((count as i32) - 1) * ws_gap;
                let block_top = cursor_bottom - block_h;
                for (idx, &wid) in workspace_ids.iter().enumerate() {
                    if idx >= count {
                        out.workspace_rects.push((wid, Rect::ZERO));
                        continue;
                    }
                    let ry = block_top + (idx as i32) * (ws_h + ws_gap);
                    out.workspace_rects
                        .push((wid, Rect::new(content_x, ry, content_w, ws_h)));
                }
                cursor_bottom = block_top - ws_gap;
            }
        }
    }

    // Maintain 1:1 length consistency with `workspace_ids` even when zero workspaces fit.
    if out.workspace_rects.len() < workspace_ids.len() {
        for &wid in &workspace_ids[out.workspace_rects.len()..] {
            out.workspace_rects.push((wid, Rect::ZERO));
        }
    }

    // Place `+ Yeni Sekme` directly below the last tab when tabs fit without scrolling,
    // and clamp it to the bottom pinned slot right below `tab_list_clip` when tabs overflow
    // so it never scrolls off-screen when many tabs are open.
    let new_tab_h = scale_px(NEW_TAB_HEIGHT_LOGICAL, dpi_scale);
    let can_fit_new_tab = cursor_bottom - avail_top >= new_tab_h;
    let max_pinned_new_tab_y = cursor_bottom - new_tab_h;
    let max_clip_bottom = if can_fit_new_tab {
        (max_pinned_new_tab_y - row_gap).max(avail_top)
    } else {
        cursor_bottom.max(avail_top)
    };
    let max_tab_list_clip = if max_clip_bottom > avail_top {
        Rect::new(content_x, avail_top, content_w, max_clip_bottom - avail_top)
    } else {
        Rect::ZERO
    };

    let seq = build_tab_strip_sequence(
        tab_ids,
        pinned_tab_ids,
        tab_groups,
        tab_group_memberships,
    );
    let group_hdr_h = scale_px(
        if rail_wide_enough {
            GROUP_HEADER_HEIGHT_LOGICAL
        } else {
            GROUP_HEADER_NARROW_HEIGHT_LOGICAL
        },
        dpi_scale,
    )
    .max(1);
    let total_content_h = if seq.is_empty() {
        0
    } else {
        let mut total = 0i64;
        for (i, &item) in seq.iter().enumerate() {
            if i > 0 {
                total += row_gap as i64;
            }
            total += match item {
                TabStripItem::GroupHeader(_) => group_hdr_h as i64,
                TabStripItem::Tab(_) => row_h as i64,
            };
        }
        total
    };
    out.max_tab_scroll = if max_tab_list_clip.is_empty() {
        0
    } else {
        (total_content_h - (max_tab_list_clip.h as i64))
            .max(0)
            .min(i32::MAX as i64) as i32
    };

    if can_fit_new_tab {
        let natural_y = if seq.is_empty() || max_tab_list_clip.is_empty() {
            avail_top
        } else {
            ((max_tab_list_clip.y as i64) + total_content_h + (row_gap as i64))
                .min(max_pinned_new_tab_y as i64) as i32
        };
        let new_tab_y = natural_y.min(max_pinned_new_tab_y).max(avail_top);
        out.new_tab_btn = Rect::new(content_x, new_tab_y, content_w, new_tab_h);
        let trimmed_clip_bottom = (new_tab_y - row_gap).max(avail_top);
        out.tab_list_clip = if trimmed_clip_bottom > avail_top {
            Rect::new(
                content_x,
                avail_top,
                content_w,
                trimmed_clip_bottom - avail_top,
            )
        } else {
            Rect::ZERO
        };
    } else {
        out.tab_list_clip = max_tab_list_clip;
    }
    let scroll = tab_scroll_offset.clamp(0, out.max_tab_scroll) as i64;

    let close_size = scale_px(18, dpi_scale);
    let close_pad = scale_px(6, dpi_scale);
    let mute_size = scale_px(MUTE_BTN_SIZE_LOGICAL, dpi_scale).max(12);
    let mute_collapsed_size = scale_px(13, dpi_scale).max(10);
    let mute_gap = scale_px(2, dpi_scale);

    for &tid in tab_ids {
        out.tab_rects.push((tid, Rect::ZERO, Rect::ZERO));
    }

    let mut cur_y = (out.tab_list_clip.y as i64) - scroll;
    for item in seq {
        match item {
            TabStripItem::GroupHeader(gid) => {
                let raw_y = cur_y;
                cur_y += (group_hdr_h as i64) + (row_gap as i64);
                let gr = clip_vertical(out.tab_list_clip, raw_y, group_hdr_h);
                if !gr.is_empty() {
                    out.tab_group_rects.push((gid, gr));
                }
            }
            TabStripItem::Tab(tab_id) => {
                let raw_y = cur_y;
                cur_y += (row_h as i64) + (row_gap as i64);
                let tab_rect = clip_vertical(out.tab_list_clip, raw_y, row_h);
                let close_rect = if rail_wide_enough
                    && !pinned_tab_ids.contains(&tab_id)
                    && !tab_rect.is_empty()
                    && tab_rect.w >= close_size + 2 * close_pad
                {
                    let raw_close_y = raw_y + ((row_h - close_size) / 2) as i64;
                    let clipped_v = clip_vertical(tab_rect, raw_close_y, close_size);
                    if clipped_v.is_empty() {
                        Rect::ZERO
                    } else {
                        Rect::new(
                            tab_rect.right() - close_pad - close_size,
                            clipped_v.y,
                            close_size,
                            clipped_v.h,
                        )
                    }
                } else {
                    Rect::ZERO
                };
                if !tab_rect.is_empty() && audio_tab_ids.contains(&tab_id) {
                    let mute_rect = if rail_wide_enough {
                        let min_w = close_size
                            + mute_size
                            + mute_gap
                            + 2 * close_pad
                            + scale_px(24, dpi_scale);
                        if tab_rect.w >= min_w {
                            let raw_mute_y = raw_y + ((row_h - mute_size) / 2) as i64;
                            let clipped_v = clip_vertical(tab_rect, raw_mute_y, mute_size);
                            if clipped_v.is_empty() {
                                Rect::ZERO
                            } else {
                                let mute_right = if !close_rect.is_empty() {
                                    close_rect.x - mute_gap
                                } else {
                                    tab_rect.right() - close_pad
                                };
                                Rect::new(
                                    mute_right - mute_size,
                                    clipped_v.y,
                                    mute_size,
                                    clipped_v.h,
                                )
                            }
                        } else {
                            Rect::ZERO
                        }
                    } else if tab_rect.w >= mute_collapsed_size {
                        let clipped_v = clip_vertical(tab_rect, raw_y, mute_collapsed_size);
                        if clipped_v.is_empty() {
                            Rect::ZERO
                        } else {
                            Rect::new(
                                tab_rect.right() - mute_collapsed_size,
                                clipped_v.y,
                                mute_collapsed_size,
                                clipped_v.h,
                            )
                        }
                    } else {
                        Rect::ZERO
                    };
                    if !mute_rect.is_empty() {
                        out.tab_mute_rects.push((tab_id, mute_rect));
                    }
                }
                if let Some(slot) = out.tab_rects.iter_mut().find(|(id, _, _)| *id == tab_id) {
                    *slot = (tab_id, tab_rect, close_rect);
                }
            }
        }
    }

    out
}

fn max_fitting_rows(avail_h: i32, row_h: i32, gap: i32) -> usize {
    if avail_h < row_h || row_h <= 0 {
        return 0;
    }
    let step = (row_h as i64) + (gap as i64);
    (1 + ((avail_h - row_h) as i64) / step).max(0) as usize
}

fn clip_vertical(clip: Rect, raw_y: i64, item_h: i32) -> Rect {
    if clip.is_empty() || item_h <= 0 {
        return Rect::ZERO;
    }
    let vis_top = raw_y.max(clip.y as i64);
    let vis_bottom = (raw_y + item_h as i64).min(clip.bottom() as i64);
    if vis_bottom <= vis_top {
        return Rect::ZERO;
    }
    Rect::new(
        clip.x,
        vis_top as i32,
        clip.w,
        (vis_bottom - vis_top) as i32,
    )
}

struct SplitLayout {
    primary_webview: Rect,
    split_divider: Option<Rect>,
    secondary_webview: Option<Rect>,
    split_left_header: Rect,
    split_left_close: Rect,
    split_swap_btn: Rect,
    split_right_header: Rect,
    split_right_close: Rect,
}

fn compute_split_panes_with_headers(
    inner: Rect,
    dpi_scale: f32,
    split_ratio: Option<f32>,
    show_headers: bool,
) -> SplitLayout {
    let Some(raw_ratio) = split_ratio else {
        return SplitLayout {
            primary_webview: inner,
            split_divider: None,
            secondary_webview: None,
            split_left_header: Rect::ZERO,
            split_left_close: Rect::ZERO,
            split_swap_btn: Rect::ZERO,
            split_right_header: Rect::ZERO,
            split_right_close: Rect::ZERO,
        };
    };
    let ratio = if raw_ratio.is_finite() {
        raw_ratio.clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO)
    } else {
        DEFAULT_SPLIT_RATIO
    };
    let gap = scale_px(SPLIT_GAP_LOGICAL, dpi_scale).min(inner.w);
    let avail_w = inner.w - gap;
    let primary_w = ((avail_w as f32) * ratio).round() as i32;
    let primary_w = primary_w.clamp(0, avail_w);
    let secondary_w = avail_w - primary_w;

    let hdr_h = if show_headers && inner.h > 0 {
        scale_px(SPLIT_HEADER_HEIGHT_LOGICAL, dpi_scale).min(inner.h)
    } else {
        0
    };
    let web_y = inner.y + hdr_h;
    let web_h = (inner.h - hdr_h).max(0);

    let divider = Rect::new(inner.x + primary_w, inner.y, gap, inner.h);
    let sec_x = divider.right();
    let btn_sz = scale_px(SPLIT_HEADER_BTN_SIZE_LOGICAL, dpi_scale).min(hdr_h);
    let btn_pad = scale_px(3, dpi_scale);
    let btn_gap = scale_px(2, dpi_scale);

    let split_left_header = if hdr_h > 0 && primary_w > 0 {
        Rect::new(inner.x, inner.y, primary_w, hdr_h)
    } else {
        Rect::ZERO
    };
    let (split_left_close, split_swap_btn) = if !split_left_header.is_empty() && btn_sz > 0 {
        let by = split_left_header.y + (split_left_header.h - btn_sz) / 2;
        let close = if split_left_header.w >= btn_sz + 2 * btn_pad {
            Rect::new(
                split_left_header.right() - btn_pad - btn_sz,
                by,
                btn_sz,
                btn_sz,
            )
        } else {
            Rect::ZERO
        };
        let swap = if !close.is_empty()
            && split_left_header.w >= 2 * btn_sz + btn_gap + 2 * btn_pad
        {
            Rect::new(close.x - btn_gap - btn_sz, by, btn_sz, btn_sz)
        } else {
            Rect::ZERO
        };
        (close, swap)
    } else {
        (Rect::ZERO, Rect::ZERO)
    };

    let split_right_header = if hdr_h > 0 && secondary_w > 0 {
        Rect::new(sec_x, inner.y, secondary_w, hdr_h)
    } else {
        Rect::ZERO
    };
    let split_right_close = if !split_right_header.is_empty()
        && btn_sz > 0
        && split_right_header.w >= btn_sz + 2 * btn_pad
    {
        let by = split_right_header.y + (split_right_header.h - btn_sz) / 2;
        Rect::new(
            split_right_header.right() - btn_pad - btn_sz,
            by,
            btn_sz,
            btn_sz,
        )
    } else {
        Rect::ZERO
    };

    SplitLayout {
        primary_webview: Rect::new(inner.x, web_y, primary_w, web_h),
        split_divider: Some(divider),
        secondary_webview: Some(Rect::new(sec_x, web_y, secondary_w, web_h)),
        split_left_header,
        split_left_close,
        split_swap_btn,
        split_right_header,
        split_right_close,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rects_overlap(a: Rect, b: Rect) -> bool {
        if a.is_empty() || b.is_empty() {
            return false;
        }
        a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
    }

    fn rect_contains_rect(outer: Rect, inner: Rect) -> bool {
        if inner.is_empty() {
            return true;
        }
        if outer.is_empty() {
            return false;
        }
        inner.x >= outer.x
            && inner.y >= outer.y
            && inner.right() <= outer.right()
            && inner.bottom() <= outer.bottom()
    }

    fn rect_center(r: Rect) -> (i32, i32) {
        (r.x + r.w / 2, r.y + r.h / 2)
    }

    fn assert_pairwise_disjoint(rects: &[Rect], label: &str) {
        for (i, &a) in rects.iter().enumerate() {
            for &b in rects.iter().skip(i + 1) {
                assert!(
                    !rects_overlap(a, b),
                    "{label}: rects overlapped: {a:?} vs {b:?}"
                );
            }
        }
    }

    fn assert_layout_invariants(layout: &ChromeLayout) {
        assert!(layout.window.w >= 0 && layout.window.h >= 0);
        assert!(layout.max_tab_scroll >= 0);

        let all_chrome_rects = [
            layout.top_tab_strip,
            layout.top_bar,
            layout.left_rail,
            layout.sidebar_toggle_btn,
            layout.back_btn,
            layout.forward_btn,
            layout.reload_btn,
            layout.home_btn,
            layout.url_box,
            layout.shield_btn,
            layout.zoom_btn,
            layout.passwords_btn,
            layout.downloads_btn,
            layout.game_mode_btn,
            layout.split_btn,
            layout.ram_btn,
            layout.menu_btn,
            layout.win_min_btn,
            layout.win_max_btn,
            layout.win_close_btn,
            layout.tab_list_clip,
            layout.new_tab_btn,
            layout.settings_btn,
            layout.url_bookmark_btn,
            layout.canvas_outer,
            layout.primary_webview,
            layout.split_left_header,
            layout.split_left_close,
            layout.split_swap_btn,
            layout.split_right_header,
            layout.split_right_close,
        ];
        for r in all_chrome_rects {
            assert!(r.w >= 0 && r.h >= 0, "negative size in {r:?}");
            assert!(
                rect_contains_rect(layout.window, r),
                "rect {r:?} outside window {:?}",
                layout.window
            );
        }

        // Bars vs webviews must never overlap.
        assert!(!rects_overlap(layout.top_tab_strip, layout.top_bar));
        assert!(!rects_overlap(layout.top_tab_strip, layout.primary_webview));
        assert!(!rects_overlap(layout.top_bar, layout.left_rail));
        assert!(!rects_overlap(layout.top_bar, layout.primary_webview));
        assert!(!rects_overlap(layout.left_rail, layout.primary_webview));
        assert!(rect_contains_rect(
            layout.canvas_outer,
            layout.primary_webview
        ));
        assert!(rect_contains_rect(layout.url_box, layout.url_bookmark_btn));

        if layout.is_top_tabs {
            assert!(layout.left_rail.is_empty());
            assert!(layout.sidebar_toggle_btn.is_empty());
            let strip_items = [
                layout.tab_list_clip,
                layout.new_tab_btn,
                layout.win_min_btn,
                layout.win_max_btn,
                layout.win_close_btn,
            ];
            for r in strip_items {
                assert!(
                    rect_contains_rect(layout.top_tab_strip, r),
                    "strip item {r:?} outside top_tab_strip {:?}",
                    layout.top_tab_strip
                );
            }
            assert_pairwise_disjoint(&strip_items, "top_tab_strip_items");
            for &(_, tab_r, close_r) in &layout.tab_rects {
                assert!(rect_contains_rect(layout.tab_list_clip, tab_r));
                assert!(rect_contains_rect(tab_r, close_r));
            }
            for &(mute_tid, mute_r) in &layout.tab_mute_rects {
                let &(_, tab_r, close_r) = layout
                    .tab_rects
                    .iter()
                    .find(|&&(id, _, _)| id == mute_tid)
                    .expect("mute tab must exist");
                assert!(rect_contains_rect(tab_r, mute_r));
                assert!(!rects_overlap(mute_r, close_r));
            }

            let mut toolbar_items = vec![
                layout.back_btn,
                layout.forward_btn,
                layout.reload_btn,
                layout.home_btn,
                layout.url_box,
                layout.shield_btn,
                layout.zoom_btn,
                layout.passwords_btn,
                layout.downloads_btn,
                layout.game_mode_btn,
                layout.split_btn,
                layout.ram_btn,
                layout.settings_btn,
                layout.menu_btn,
            ];
            for &(_, ws_r) in &layout.workspace_rects {
                toolbar_items.push(ws_r);
            }
            for &r in &toolbar_items {
                assert!(
                    rect_contains_rect(layout.top_bar, r),
                    "top-mode toolbar item {r:?} outside top_bar {:?}",
                    layout.top_bar
                );
            }
            assert_pairwise_disjoint(&toolbar_items, "top_mode_toolbar_items");
        } else {
            // Top bar buttons & url_box must fit in top_bar and not overlap each other.
            let top_items = [
                layout.sidebar_toggle_btn,
                layout.back_btn,
                layout.forward_btn,
                layout.reload_btn,
                layout.home_btn,
                layout.url_box,
                layout.shield_btn,
                layout.zoom_btn,
                layout.passwords_btn,
                layout.downloads_btn,
                layout.game_mode_btn,
                layout.split_btn,
                layout.ram_btn,
                layout.menu_btn,
                layout.win_min_btn,
                layout.win_max_btn,
                layout.win_close_btn,
            ];
            for r in top_items {
                assert!(
                    rect_contains_rect(layout.top_bar, r),
                    "top bar item {r:?} outside top_bar {:?}",
                    layout.top_bar
                );
            }
            assert_pairwise_disjoint(&top_items, "top_bar_items");

            // Left rail items must stay inside left_rail and not overlap each other.
            let mut rail_sections = vec![layout.tab_list_clip, layout.new_tab_btn, layout.settings_btn];
            for &(_, tab_r, close_r) in &layout.tab_rects {
                assert!(tab_r.w >= 0 && tab_r.h >= 0);
                assert!(close_r.w >= 0 && close_r.h >= 0);
                assert!(
                    rect_contains_rect(layout.tab_list_clip, tab_r),
                    "tab_r {tab_r:?} outside tab_list_clip {:?}",
                    layout.tab_list_clip
                );
                assert!(
                    rect_contains_rect(tab_r, close_r),
                    "close_r {close_r:?} outside tab_r {tab_r:?}"
                );
            }
            for &(mute_tid, mute_r) in &layout.tab_mute_rects {
                let &(_, tab_r, close_r) = layout
                    .tab_rects
                    .iter()
                    .find(|&&(id, _, _)| id == mute_tid)
                    .expect("mute tab must exist");
                assert!(rect_contains_rect(tab_r, mute_r));
                assert!(!rects_overlap(mute_r, close_r));
            }
            assert!(
                rect_contains_rect(layout.left_rail, layout.new_tab_btn),
                "new_tab_btn {:?} outside left_rail {:?}",
                layout.new_tab_btn,
                layout.left_rail
            );
            for &(_, ws_r) in &layout.workspace_rects {
                assert!(ws_r.w >= 0 && ws_r.h >= 0);
                assert!(
                    rect_contains_rect(layout.left_rail, ws_r),
                    "ws_r {ws_r:?} outside left_rail {:?}",
                    layout.left_rail
                );
                rail_sections.push(ws_r);
            }
            assert!(rect_contains_rect(layout.left_rail, layout.tab_list_clip));
            assert!(rect_contains_rect(layout.left_rail, layout.settings_btn));
            assert_pairwise_disjoint(&rail_sections, "left_rail_sections");
        }

        // Split view invariants.
        if let (Some(sec), Some(div)) = (layout.secondary_webview, layout.split_divider) {
            assert!(sec.w >= 0 && sec.h >= 0);
            assert!(div.w >= 0 && div.h >= 0);
            assert!(rect_contains_rect(layout.canvas_outer, sec));
            assert!(rect_contains_rect(layout.canvas_outer, div));
            assert!(!rects_overlap(layout.top_bar, sec));
            assert!(!rects_overlap(layout.left_rail, sec));
            assert!(!rects_overlap(layout.top_bar, div));
            assert!(!rects_overlap(layout.left_rail, div));
            assert_pairwise_disjoint(
                &[
                    layout.split_left_header,
                    layout.primary_webview,
                    div,
                    layout.split_right_header,
                    sec,
                ],
                "split_panes",
            );
            assert!(rect_contains_rect(layout.split_left_header, layout.split_left_close));
            assert!(rect_contains_rect(layout.split_left_header, layout.split_swap_btn));
            assert!(!rects_overlap(layout.split_left_close, layout.split_swap_btn));
            assert!(rect_contains_rect(layout.split_right_header, layout.split_right_close));
        }
    }

    #[test]
    fn rect_primitives_behave_safely() {
        assert!(Rect::ZERO.is_empty());
        assert!(!Rect::ZERO.contains(0, 0));
        let r = Rect::new(10, 20, -5, -1);
        assert_eq!(r, Rect::new(10, 20, 0, 0));
        assert!(r.is_empty());
        assert!(!r.contains(10, 20));

        let box_r = Rect::new(10, 20, 30, 40);
        assert_eq!(box_r.right(), 40);
        assert_eq!(box_r.bottom(), 60);
        assert!(box_r.contains(10, 20));
        assert!(box_r.contains(39, 59));
        assert!(!box_r.contains(40, 20));
        assert!(!box_r.contains(10, 60));

        let max_r = Rect::new(i32::MAX - 5, i32::MAX - 5, 100, 100);
        assert_eq!(max_r.right(), i32::MAX);
        assert_eq!(max_r.bottom(), i32::MAX);
    }

    #[test]
    fn scale_px_clamps_non_finite_and_out_of_range_dpi() {
        assert_eq!(scale_px(36, 1.0), 36);
        assert_eq!(scale_px(36, 1.5), 54);
        assert_eq!(scale_px(36, f32::NAN), 36);
        assert_eq!(scale_px(36, f32::INFINITY), 36);
        assert_eq!(scale_px(36, 0.0), 36);
        assert_eq!(scale_px(36, -2.0), 36);
        assert_eq!(scale_px(36, 100.0), 144);
    }

    #[test]
    fn normal_1280x720_collapsed_and_expanded_zero_occlusion_and_hit_testing() {
        let tabs = [10, 20, 30];
        let workspaces = [1, 2, 3];

        // Collapsed (48px rail)
        let collapsed = compute_layout(1280, 720, 1.0, false, false, None, &tabs, 0, &workspaces);
        assert_layout_invariants(&collapsed);
        assert_eq!(collapsed.top_bar, Rect::new(0, 0, 1280, 36));
        assert_eq!(collapsed.left_rail, Rect::new(0, 36, 48, 684));
        assert_eq!(collapsed.canvas_outer, Rect::new(48, 36, 1232, 684));
        assert_eq!(collapsed.primary_webview, Rect::new(54, 42, 1220, 672));
        assert!(collapsed.secondary_webview.is_none());
        assert!(collapsed.split_divider.is_none());

        // Collapsed tab close buttons must be ZERO so clicking a tab icon never closes it.
        assert_eq!(collapsed.tab_rects.len(), 3);
        for &(tid, tab_r, close_r) in &collapsed.tab_rects {
            assert!(!tab_r.is_empty());
            assert_eq!(close_r, Rect::ZERO);
            let (cx, cy) = rect_center(tab_r);
            assert_eq!(hit_test(&collapsed, cx, cy), HitTarget::Tab(tid));
        }

        // Expanded (190px rail)
        let expanded = compute_layout(1280, 720, 1.0, true, false, None, &tabs, 0, &workspaces);
        assert_layout_invariants(&expanded);
        assert_eq!(expanded.top_bar, Rect::new(0, 0, 1280, 36));
        assert_eq!(expanded.left_rail, Rect::new(0, 36, 190, 684));
        assert_eq!(expanded.canvas_outer, Rect::new(190, 36, 1090, 684));
        assert_eq!(expanded.primary_webview, Rect::new(196, 42, 1078, 672));

        // Verify all top bar & rail controls are hit-testable.
        let checks = [
            (expanded.sidebar_toggle_btn, HitTarget::SidebarToggle),
            (expanded.back_btn, HitTarget::Back),
            (expanded.forward_btn, HitTarget::Forward),
            (expanded.reload_btn, HitTarget::Reload),
            (expanded.home_btn, HitTarget::Home),
            (expanded.url_box, HitTarget::UrlBox),
            (expanded.shield_btn, HitTarget::Shield),
            (expanded.split_btn, HitTarget::SplitToggle),
            (expanded.ram_btn, HitTarget::RamPill),
            (expanded.menu_btn, HitTarget::Menu),
            (expanded.win_min_btn, HitTarget::WinMin),
            (expanded.win_max_btn, HitTarget::WinMax),
            (expanded.win_close_btn, HitTarget::WinClose),
            (expanded.new_tab_btn, HitTarget::NewTab),
            (expanded.settings_btn, HitTarget::Settings),
        ];
        for (rect, expected) in checks {
            assert!(!rect.is_empty(), "expected non-empty rect for {expected:?}");
            let (cx, cy) = rect_center(rect);
            assert_eq!(hit_test(&expanded, cx, cy), expected);
        }

        // Drag area in empty top_bar gap between home and url_box.
        let drag_x = expanded.home_btn.right() + 4;
        assert!(drag_x < expanded.url_box.x);
        assert_eq!(hit_test(&expanded, drag_x, 18), HitTarget::DragArea);

        // Expanded tabs have non-empty close_btn that hits TabClose.
        for &(tid, tab_r, close_r) in &expanded.tab_rects {
            assert!(!close_r.is_empty());
            let (cx, cy) = rect_center(close_r);
            assert_eq!(hit_test(&expanded, cx, cy), HitTarget::TabClose(tid));
            assert_eq!(hit_test(&expanded, tab_r.x + 4, cy), HitTarget::Tab(tid));
        }

        // Workspace buttons hit Workspace(id).
        for &(wid, ws_r) in &expanded.workspace_rects {
            assert!(!ws_r.is_empty());
            let (cx, cy) = rect_center(ws_r);
            assert_eq!(hit_test(&expanded, cx, cy), HitTarget::Workspace(wid));
        }

        // Clicking inside webview hits None.
        let (wx, wy) = rect_center(expanded.primary_webview);
        assert_eq!(hit_test(&expanded, wx, wy), HitTarget::None);
    }

    #[test]
    fn fullscreen_collapses_chrome_and_supports_split_view() {
        let tabs = [1, 2];
        let workspaces = [1];

        let fs_single = compute_layout(1280, 720, 1.0, true, true, None, &tabs, 0, &workspaces);
        assert_layout_invariants(&fs_single);
        assert!(fs_single.top_bar.is_empty());
        assert!(fs_single.left_rail.is_empty());
        assert!(fs_single.url_box.is_empty());
        assert!(fs_single.settings_btn.is_empty());
        assert!(fs_single.new_tab_btn.is_empty());
        assert!(fs_single.tab_rects.is_empty());
        assert!(fs_single.workspace_rects.is_empty());
        assert_eq!(fs_single.primary_webview, Rect::new(0, 0, 1280, 720));
        assert_eq!(hit_test(&fs_single, 10, 10), HitTarget::None);
        assert_eq!(hit_test(&fs_single, 640, 360), HitTarget::None);

        let fs_split = compute_layout(1280, 720, 1.0, true, true, Some(0.5), &tabs, 0, &workspaces);
        assert_layout_invariants(&fs_split);
        let div = fs_split.split_divider.expect("split divider in fullscreen");
        let sec = fs_split
            .secondary_webview
            .expect("secondary webview in fullscreen");
        assert_eq!(fs_split.primary_webview.w + div.w + sec.w, 1280);
        assert_eq!(fs_split.primary_webview.h, 720);
        let (dx, dy) = rect_center(div);
        assert_eq!(hit_test(&fs_split, dx, dy), HitTarget::SplitDivider);
    }

    #[test]
    fn extreme_sizes_and_bad_floats_never_panic_or_overlap() {
        let tabs: Vec<TabId> = (1..=10).collect();
        let workspaces = [1, 2, 3, 4];

        // Review Focus #5: 500x320 at 1.5 DPI with expanded 190px rail + Split View
        let narrow = compute_layout(500, 320, 1.5, true, false, Some(0.5), &tabs, 0, &workspaces);
        assert_layout_invariants(&narrow);
        let div = narrow.split_divider.unwrap();
        let sec = narrow.secondary_webview.unwrap();
        let inner_w = narrow.canvas_outer.w - 2 * scale_px(6, 1.5);
        assert_eq!(narrow.primary_webview.w + div.w + sec.w, inner_w);

        // 0x0 and negative window dimensions
        for (w, h) in [(0, 0), (-100, -50), (1, 1), (40, 20), (200, 60)] {
            let l = compute_layout(w, h, 1.5, true, false, Some(0.5), &tabs, 0, &workspaces);
            assert_layout_invariants(&l);
        }

        // Non-finite / out-of-range DPI, split_ratio, tab_scroll_offset
        for dpi in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -3.0, 100.0] {
            for ratio in [
                None,
                Some(f32::NAN),
                Some(f32::INFINITY),
                Some(-5.0),
                Some(9.0),
            ] {
                for scroll in [-500, i32::MIN, 0, i32::MAX] {
                    let l = compute_layout(
                        500,
                        320,
                        dpi,
                        true,
                        false,
                        ratio,
                        &tabs,
                        scroll,
                        &workspaces,
                    );
                    assert_layout_invariants(&l);
                }
            }
        }
    }

    #[test]
    fn tab_scrolling_clips_and_never_steals_clicks() {
        let tabs: Vec<TabId> = (1..=30).collect();
        let workspaces = [1, 2, 3];

        let top = compute_layout(1280, 600, 1.0, true, false, None, &tabs, 0, &workspaces);
        assert_layout_invariants(&top);
        assert!(top.max_tab_scroll > 0);
        // Bottom tabs should be clipped out when scrolled to 0.
        assert!(top.tab_rects.last().unwrap().1.is_empty());

        let mid = compute_layout(
            1280,
            600,
            1.0,
            true,
            false,
            None,
            &tabs,
            top.max_tab_scroll / 2,
            &workspaces,
        );
        assert_layout_invariants(&mid);
        // First tab scrolled above top should be empty and must not steal top_bar clicks.
        assert!(mid.tab_rects[0].1.is_empty());
        assert_eq!(hit_test(&mid, 20, 18), HitTarget::SidebarToggle);

        let bottom = compute_layout(
            1280,
            600,
            1.0,
            true,
            false,
            None,
            &tabs,
            top.max_tab_scroll + 9999,
            &workspaces,
        );
        assert_layout_invariants(&bottom);
        assert!(!bottom.new_tab_btn.is_empty());
        let (nx, ny) = rect_center(bottom.new_tab_btn);
        assert_eq!(hit_test(&bottom, nx, ny), HitTarget::NewTab);
        for &(wid, ws_r) in &bottom.workspace_rects {
            let (wx, wy) = rect_center(ws_r);
            assert_eq!(hit_test(&bottom, wx, wy), HitTarget::Workspace(wid));
        }
        let (sx, sy) = rect_center(bottom.settings_btn);
        assert_eq!(hit_test(&bottom, sx, sy), HitTarget::Settings);
    }

    #[test]
    fn split_ratio_from_x_clamps_and_round_trips() {
        let single = compute_layout(1280, 720, 1.0, false, false, None, &[1], 0, &[1]);
        assert_eq!(split_ratio_from_x(&single, 500), None);

        let split = compute_layout(1280, 720, 1.0, false, false, Some(0.5), &[1, 2], 0, &[1]);
        assert_layout_invariants(&split);
        let div = split.split_divider.unwrap();
        let (dx, _) = rect_center(div);
        let round_trip = split_ratio_from_x(&split, dx).expect("ratio");
        assert!((round_trip - 0.5).abs() < 0.01, "got {round_trip}");

        assert_eq!(split_ratio_from_x(&split, -1000), Some(0.30));
        assert_eq!(split_ratio_from_x(&split, 10000), Some(0.70));

        for expected_r in [0.30_f32, 0.70_f32] {
            let s = compute_layout(
                1280,
                720,
                1.0,
                false,
                false,
                Some(expected_r),
                &[1, 2],
                0,
                &[1],
            );
            let d = s.split_divider.unwrap();
            let (cx, _) = rect_center(d);
            let got = split_ratio_from_x(&s, cx).unwrap();
            assert!(
                (got - expected_r).abs() < 0.01,
                "expected {expected_r}, got {got}"
            );
        }
    }

    #[test]
    fn expanded_workspaces_wrap_cleanly_across_multiple_rows() {
        let workspaces = [1, 2, 3, 4, 5];
        let layout = compute_layout(1280, 720, 1.0, true, false, None, &[1], 0, &workspaces);
        assert_layout_invariants(&layout);
        assert_eq!(layout.workspace_rects.len(), 5);
        for &(wid, r) in &layout.workspace_rects {
            assert!(!r.is_empty());
            let (cx, cy) = rect_center(r);
            assert_eq!(hit_test(&layout, cx, cy), HitTarget::Workspace(wid));
        }
        // First 3 on row 0, next 2 on row 1 (lower y).
        assert_eq!(layout.workspace_rects[0].1.y, layout.workspace_rects[2].1.y);
        assert!(layout.workspace_rects[3].1.y > layout.workspace_rects[0].1.y);
    }

    #[test]
    fn regression_url_box_preserved_on_narrow_and_hidpi_snapped_windows() {
        let tabs = [1, 2];
        let workspaces = [1, 2];

        let snapped_15 = compute_layout(500, 320, 1.5, true, false, None, &tabs, 0, &workspaces);
        assert_layout_invariants(&snapped_15);
        assert!(
            !snapped_15.url_box.is_empty(),
            "url_box must remain visible at 500x320 @ 1.5 DPI"
        );
        assert!(snapped_15.url_box.w >= scale_px(60, 1.5));

        let snapped_20 = compute_layout(800, 720, 2.0, true, false, None, &tabs, 0, &workspaces);
        assert_layout_invariants(&snapped_20);
        assert!(
            !snapped_20.url_box.is_empty(),
            "url_box must remain visible at 800x720 @ 2.0 DPI"
        );
        assert!(snapped_20.url_box.w >= scale_px(110, 2.0));
    }

    #[test]
    fn regression_win_close_flush_right_and_reachable_at_narrow_width() {
        let normal = compute_layout(1280, 720, 1.0, false, false, None, &[1], 0, &[1]);
        assert_layout_invariants(&normal);
        assert_eq!(normal.win_close_btn.right(), normal.top_bar.right());
        assert_eq!(
            hit_test(&normal, normal.top_bar.right() - 1, 0),
            HitTarget::WinClose
        );

        let ultra_narrow = compute_layout(20, 320, 1.0, false, false, None, &[1], 0, &[1]);
        assert_layout_invariants(&ultra_narrow);
        assert!(!ultra_narrow.win_close_btn.is_empty());
        assert_eq!(ultra_narrow.win_close_btn.right(), 20);
        assert_eq!(ultra_narrow.win_close_btn.w, 20);
        assert_eq!(hit_test(&ultra_narrow, 10, 10), HitTarget::WinClose);
    }

    #[test]
    fn regression_workspace_rects_maintain_one_to_one_length_when_tight() {
        let workspaces: Vec<WorkspaceId> = (1..=10).collect();
        let l = compute_layout(1280, 80, 1.0, false, false, None, &[1, 2], 0, &workspaces);
        assert_layout_invariants(&l);
        assert!(!l.left_rail.is_empty());
        assert_eq!(l.workspace_rects.len(), workspaces.len());
        assert_eq!(l.max_tab_scroll, 0);
    }

    #[test]
    fn regression_workspaces_never_starve_tab_list_clip_when_tabs_present() {
        let workspaces: Vec<WorkspaceId> = (1..=10).collect();
        let tabs: Vec<TabId> = (1..=3).collect();
        let l = compute_layout(1280, 200, 1.0, true, false, None, &tabs, 0, &workspaces);
        assert_layout_invariants(&l);
        assert!(
            !l.tab_list_clip.is_empty(),
            "tab_list_clip must not be starved by workspaces"
        );
        assert!(!l.tab_rects[0].1.is_empty());

        // Guard empty divider in split_ratio_from_x.
        let zero_split = compute_layout(50, 300, 1.0, true, false, Some(0.5), &tabs, 0, &[1]);
        assert_layout_invariants(&zero_split);
        if zero_split.split_divider.is_some_and(|d| d.is_empty()) {
            assert_eq!(split_ratio_from_x(&zero_split, 25), None);
        }
    }

    #[test]
    fn regression_sweep_widths_across_dpi_scales_cleanly() {
        let tabs = [1, 2, 3];
        let workspaces = [1, 2, 3];
        for dpi in [1.0_f32, 1.5, 2.0, 3.0, 4.0] {
            for w in (1..=2000).step_by(17) {
                let l = compute_layout(w, 720, dpi, true, false, Some(0.5), &tabs, 0, &workspaces);
                assert_layout_invariants(&l);
                assert_eq!(l.win_close_btn.right(), l.top_bar.right());
                assert!(!l.win_close_btn.is_empty());
            }
        }
    }

    #[test]
    fn home_button_and_layout_options_toggle_chrome_cleanly() {
        let tabs = [1, 2, 3];
        let workspaces = [1, 2, 3];

        let default_layout =
            compute_layout(1280, 720, 1.0, false, false, None, &tabs, 0, &workspaces);
        assert_layout_invariants(&default_layout);
        assert!(!default_layout.home_btn.is_empty());
        assert!(default_layout.home_btn.x >= default_layout.reload_btn.right());
        assert!(default_layout.home_btn.right() <= default_layout.url_box.x);
        let (hx, hy) = rect_center(default_layout.home_btn);
        assert_eq!(hit_test(&default_layout, hx, hy), HitTarget::Home);

        // Hide Home button only.
        let no_home = compute_layout_with_options(
            1280,
            720,
            1.0,
            false,
            false,
            None,
            &tabs,
            0,
            &workspaces,
            LayoutOptions {
                tab_bar_position: TabBarPosition::Left,
                show_home_button: false,
                show_ram_pill: true,
                show_workspaces: true,
                show_passwords_btn: false,
                ..LayoutOptions::default()
            },
        );
        assert_layout_invariants(&no_home);
        assert_eq!(no_home.home_btn, Rect::ZERO);
        assert!(!no_home.ram_btn.is_empty());
        assert!(no_home.workspace_rects.iter().all(|(_, r)| !r.is_empty()));

        // Hide RAM pill only.
        let no_ram = compute_layout_with_options(
            1280,
            720,
            1.0,
            false,
            false,
            None,
            &tabs,
            0,
            &workspaces,
            LayoutOptions {
                tab_bar_position: TabBarPosition::Left,
                show_home_button: true,
                show_ram_pill: false,
                show_workspaces: true,
                show_passwords_btn: false,
                ..LayoutOptions::default()
            },
        );
        assert_layout_invariants(&no_ram);
        assert!(!no_ram.home_btn.is_empty());
        assert_eq!(no_ram.ram_btn, Rect::ZERO);
        assert!(no_ram.workspace_rects.iter().all(|(_, r)| !r.is_empty()));

        // Hide workspaces only -> 1:1 length preserved, all ZERO, extra height returned to tab_list_clip.
        let no_ws = compute_layout_with_options(
            1280,
            720,
            1.0,
            false,
            false,
            None,
            &tabs,
            0,
            &workspaces,
            LayoutOptions {
                tab_bar_position: TabBarPosition::Left,
                show_home_button: true,
                show_ram_pill: true,
                show_workspaces: false,
                show_passwords_btn: false,
                ..LayoutOptions::default()
            },
        );
        assert_layout_invariants(&no_ws);
        assert_eq!(no_ws.workspace_rects.len(), workspaces.len());
        assert!(no_ws.workspace_rects.iter().all(|(_, r)| *r == Rect::ZERO));
        // With few tabs, `+ Yeni Sekme` sits directly below the last tab; when tabs overflow,
        // hiding workspaces returns the extra vertical budget to `tab_list_clip`.
        let many_tabs: Vec<TabId> = (1..=30).collect();
        let default_overflow = compute_layout(
            1280,
            720,
            1.0,
            false,
            false,
            None,
            &many_tabs,
            0,
            &workspaces,
        );
        let no_ws_overflow = compute_layout_with_options(
            1280,
            720,
            1.0,
            false,
            false,
            None,
            &many_tabs,
            0,
            &workspaces,
            LayoutOptions {
                tab_bar_position: TabBarPosition::Left,
                show_home_button: true,
                show_ram_pill: true,
                show_workspaces: false,
                show_passwords_btn: false,
                ..LayoutOptions::default()
            },
        );
        assert_layout_invariants(&no_ws_overflow);
        assert!(no_ws_overflow.tab_list_clip.h > default_overflow.tab_list_clip.h);
        assert!(no_ws_overflow.max_tab_scroll < default_overflow.max_tab_scroll);

        // Hide all three together.
        let minimal = compute_layout_with_options(
            1280,
            720,
            1.0,
            true,
            false,
            None,
            &tabs,
            0,
            &workspaces,
            LayoutOptions {
                tab_bar_position: TabBarPosition::Left,
                show_home_button: false,
                show_ram_pill: false,
                show_workspaces: false,
                show_passwords_btn: true,
                ..LayoutOptions::default()
            },
        );
        assert_layout_invariants(&minimal);
        assert_eq!(minimal.home_btn, Rect::ZERO);
        assert_eq!(minimal.ram_btn, Rect::ZERO);
        assert!(!minimal.passwords_btn.is_empty());
        let (px, py) = rect_center(minimal.passwords_btn);
        assert_eq!(hit_test(&minimal, px, py), HitTarget::Passwords);
        assert!(minimal.workspace_rects.iter().all(|(_, r)| *r == Rect::ZERO));
        assert!(!minimal.url_box.is_empty());
    }

    #[test]
    fn top_tabs_layout_overflow_scroll_and_hit_testing_work() {
        let tabs = [10u64, 20, 30];
        let workspaces = [1u64, 2, 3];
        let opts = LayoutOptions {
            tab_bar_position: TabBarPosition::Top,
            show_home_button: true,
            show_ram_pill: true,
            show_workspaces: true,
            show_passwords_btn: true,
            show_bookmark_star: true,
            ..LayoutOptions::default()
        };

        let layout = compute_layout_with_options(
            1280,
            720,
            1.0,
            false,
            false,
            Some(0.5),
            &tabs,
            0,
            &workspaces,
            opts.clone(),
        );
        assert_layout_invariants(&layout);
        assert!(layout.is_top_tabs);
        assert_eq!(layout.top_tab_strip, Rect::new(0, 0, 1280, 36));
        assert_eq!(layout.top_bar, Rect::new(0, 36, 1280, 40));
        assert_eq!(layout.left_rail, Rect::ZERO);
        assert_eq!(layout.sidebar_toggle_btn, Rect::ZERO);
        assert_eq!(layout.canvas_outer, Rect::new(0, 76, 1280, 644));
        assert_eq!(layout.max_tab_scroll, 0);
        assert!(layout.url_box.w > 600, "top-mode url_box should be generous");

        // Hit-test tabs, close buttons, new tab, drag area, toolbar buttons, workspaces, settings.
        for &(tid, tab_r, close_r) in &layout.tab_rects {
            assert!(tab_r.w >= 116 && tab_r.w <= 210);
            assert!(!close_r.is_empty());
            let (cx, cy) = rect_center(close_r);
            assert_eq!(hit_test(&layout, cx, cy), HitTarget::TabClose(tid));
            assert_eq!(hit_test(&layout, tab_r.x + 12, cy), HitTarget::Tab(tid));
        }
        let (nx, ny) = rect_center(layout.new_tab_btn);
        assert_eq!(hit_test(&layout, nx, ny), HitTarget::NewTab);
        assert_eq!(
            hit_test(&layout, layout.new_tab_btn.right() + 20, 18),
            HitTarget::DragArea
        );
        for (r, expected) in [
            (layout.win_min_btn, HitTarget::WinMin),
            (layout.win_max_btn, HitTarget::WinMax),
            (layout.win_close_btn, HitTarget::WinClose),
            (layout.back_btn, HitTarget::Back),
            (layout.forward_btn, HitTarget::Forward),
            (layout.reload_btn, HitTarget::Reload),
            (layout.home_btn, HitTarget::Home),
            (layout.url_security_btn, HitTarget::UrlSecurity),
            (layout.url_bookmark_btn, HitTarget::UrlBookmark),
            (layout.url_box, HitTarget::UrlBox),
            (layout.shield_btn, HitTarget::Shield),
            (layout.passwords_btn, HitTarget::Passwords),
            (layout.split_btn, HitTarget::SplitToggle),
            (layout.ram_btn, HitTarget::RamPill),
            (layout.settings_btn, HitTarget::Settings),
            (layout.menu_btn, HitTarget::Menu),
        ] {
            assert!(!r.is_empty(), "missing {expected:?}");
            let (cx, cy) = rect_center(r);
            assert_eq!(hit_test(&layout, cx, cy), expected);
        }
        for &(wid, ws_r) in &layout.workspace_rects {
            assert!(!ws_r.is_empty());
            let (cx, cy) = rect_center(ws_r);
            assert_eq!(hit_test(&layout, cx, cy), HitTarget::Workspace(wid));
        }

        // Overflow horizontal scrolling with 20 tabs.
        let many_tabs: Vec<TabId> = (1..=20).collect();
        let overflow_start = compute_layout_with_options(
            1000,
            600,
            1.0,
            false,
            false,
            None,
            &many_tabs,
            0,
            &workspaces,
            opts.clone(),
        );
        assert_layout_invariants(&overflow_start);
        assert!(overflow_start.max_tab_scroll > 0);
        assert!(overflow_start.tab_rects.last().unwrap().1.is_empty());
        assert!(!overflow_start.new_tab_btn.is_empty());

        let overflow_end = compute_layout_with_options(
            1000,
            600,
            1.0,
            false,
            false,
            None,
            &many_tabs,
            overflow_start.max_tab_scroll,
            &workspaces,
            opts.clone(),
        );
        assert_layout_invariants(&overflow_end);
        assert!(overflow_end.tab_rects.first().unwrap().1.is_empty());
        assert!(!overflow_end.tab_rects.last().unwrap().1.is_empty());

        // Fullscreen collapses top_tab_strip too.
        let fs = compute_layout_with_options(
            1280,
            720,
            1.0,
            false,
            true,
            None,
            &tabs,
            0,
            &workspaces,
            opts.clone(),
        );
        assert_layout_invariants(&fs);
        assert!(!fs.is_top_tabs);
        assert!(fs.top_tab_strip.is_empty());
        assert_eq!(fs.primary_webview, Rect::new(0, 0, 1280, 720));

        // Narrow sweep keeps invariants intact and url_box / menu / settings safe.
        for dpi in [1.0_f32, 1.5, 2.0] {
            for w in (1..=1600).step_by(37) {
                let l = compute_layout_with_options(
                    w,
                    720,
                    dpi,
                    false,
                    false,
                    Some(0.5),
                    &many_tabs,
                    50,
                    &workspaces,
                    opts.clone(),
                );
                assert_layout_invariants(&l);
                assert!(!l.win_close_btn.is_empty());
                assert_eq!(l.win_close_btn.right(), l.top_tab_strip.right());
            }
        }
    }

    #[test]
    fn sidebar_width_override_interpolates_clamps_and_guards_close_buttons() {
        let tabs = [1u64, 2, 3];
        let workspaces = [1u64, 2, 3];

        // Mid-slide at 90 logical px: rail width is 90, close buttons suppressed (< 130).
        let mid_opts = LayoutOptions {
            sidebar_width_override_logical: Some(90),
            ..LayoutOptions::default()
        };
        let mid = compute_layout_with_options(
            1280,
            720,
            1.0,
            true,
            false,
            None,
            &tabs,
            0,
            &workspaces,
            mid_opts,
        );
        assert_layout_invariants(&mid);
        assert_eq!(mid.left_rail.w, 90);
        for &(_, _, close_r) in &mid.tab_rects {
            assert_eq!(close_r, Rect::ZERO);
        }

        // At 130 logical px: close buttons appear cleanly without overlapping icons.
        let wide_opts = LayoutOptions {
            sidebar_width_override_logical: Some(130),
            ..LayoutOptions::default()
        };
        let wide = compute_layout_with_options(
            1280,
            720,
            1.0,
            true,
            false,
            None,
            &tabs,
            0,
            &workspaces,
            wide_opts,
        );
        assert_layout_invariants(&wide);
        assert_eq!(wide.left_rail.w, 130);
        for &(_, _, close_r) in &wide.tab_rects {
            assert!(!close_r.is_empty());
        }

        // Clamping: below 48 clamps to 48, above 220 clamps to 220.
        let lo = compute_layout_with_options(
            1280,
            720,
            1.0,
            true,
            false,
            None,
            &tabs,
            0,
            &workspaces,
            LayoutOptions {
                sidebar_width_override_logical: Some(10),
                ..LayoutOptions::default()
            },
        );
        assert_eq!(lo.left_rail.w, 48);

        let hi = compute_layout_with_options(
            1280,
            720,
            1.0,
            true,
            false,
            None,
            &tabs,
            0,
            &workspaces,
            LayoutOptions {
                sidebar_width_override_logical: Some(999),
                ..LayoutOptions::default()
            },
        );
        assert_eq!(hi.left_rail.w, 220);
    }

    #[test]
    fn wave3_pinned_new_tab_split_headers_mute_rects_and_new_toolbar_pills() {
        let many_tabs: Vec<TabId> = (1..=30).collect();
        let workspaces = [1u64, 2, 3];

        // When only a few tabs are open, `+ Yeni Sekme` sits immediately below the last tab.
        let few = compute_layout(1280, 720, 1.0, false, false, None, &[1, 2], 0, &workspaces);
        assert_layout_invariants(&few);
        assert_eq!(few.max_tab_scroll, 0);
        let last_tab_rect = few.tab_rects.last().unwrap().1;
        assert_eq!(few.new_tab_btn.y, last_tab_rect.bottom() + TAB_ROW_GAP_LOGICAL);
        assert_eq!(
            hit_test(&few, rect_center(few.new_tab_btn).0, rect_center(few.new_tab_btn).1),
            HitTarget::NewTab
        );

        // Pinned `+ Yeni Sekme` stays visible & clickable at scroll=0 even with 30 tabs.
        let top = compute_layout(1280, 600, 1.0, true, false, None, &many_tabs, 0, &workspaces);
        assert_layout_invariants(&top);
        assert!(top.max_tab_scroll > 0);
        assert!(!top.new_tab_btn.is_empty());
        assert!(top.new_tab_btn.y >= top.tab_list_clip.bottom());
        let (nx, ny) = rect_center(top.new_tab_btn);
        assert_eq!(hit_test(&top, nx, ny), HitTarget::NewTab);

        // Split view reserves 26px headers with clickable close & swap buttons in Left & Top modes.
        for pos in [TabBarPosition::Left, TabBarPosition::Top] {
            let opts = LayoutOptions {
                tab_bar_position: pos,
                show_zoom_pill: true,
                show_downloads_btn: true,
                show_game_mode_btn: true,
                show_passwords_btn: true,
                audio_tab_ids: vec![2],
                ..LayoutOptions::default()
            };
            let l = compute_layout_with_options(
                1440,
                800,
                1.0,
                true,
                false,
                Some(0.5),
                &[1, 2, 3],
                0,
                &workspaces,
                opts,
            );
            assert_layout_invariants(&l);
            assert_eq!(l.split_left_header.h, 26);
            assert_eq!(l.split_right_header.h, 26);
            assert_eq!(l.primary_webview.y, l.split_left_header.bottom());
            assert_eq!(l.secondary_webview.unwrap().y, l.split_right_header.bottom());
            assert_eq!(hit_test(&l, rect_center(l.split_left_close).0, rect_center(l.split_left_close).1), HitTarget::SplitCloseLeft);
            assert_eq!(hit_test(&l, rect_center(l.split_swap_btn).0, rect_center(l.split_swap_btn).1), HitTarget::SplitSwap);
            assert_eq!(hit_test(&l, rect_center(l.split_right_close).0, rect_center(l.split_right_close).1), HitTarget::SplitCloseRight);
            assert_eq!(hit_test(&l, rect_center(l.zoom_btn).0, rect_center(l.zoom_btn).1), HitTarget::ZoomPill);
            assert_eq!(hit_test(&l, rect_center(l.downloads_btn).0, rect_center(l.downloads_btn).1), HitTarget::Downloads);
            assert_eq!(hit_test(&l, rect_center(l.game_mode_btn).0, rect_center(l.game_mode_btn).1), HitTarget::GameMode);

            // TabMute hits before Tab(2) and never overlaps TabClose(2).
            let &(_, mute_r) = l.tab_mute_rects.iter().find(|&&(id, _)| id == 2).expect("mute rect");
            assert!(!mute_r.is_empty());
            let (mx, my) = rect_center(mute_r);
            assert_eq!(hit_test(&l, mx, my), HitTarget::TabMute(2));
            let &(_, _, close_r) = l.tab_rects.iter().find(|&&(id, _, _)| id == 2).unwrap();
            let (cx, cy) = rect_center(close_r);
            assert_eq!(hit_test(&l, cx, cy), HitTarget::TabClose(2));
        }

        // Collapsed left rail exposes a compact 13x13 top-right mute rect so dead-center clicks activate the tab.
        let collapsed = compute_layout_with_options(
            1280,
            720,
            1.0,
            false,
            false,
            None,
            &[1, 2],
            0,
            &workspaces,
            LayoutOptions {
                audio_tab_ids: vec![2],
                ..LayoutOptions::default()
            },
        );
        assert_layout_invariants(&collapsed);
        let &(_, mute_r) = collapsed.tab_mute_rects.iter().find(|&&(id, _)| id == 2).unwrap();
        let &(_, tab_r, _) = collapsed.tab_rects.iter().find(|&&(id, _, _)| id == 2).unwrap();
        assert_eq!((mute_r.w, mute_r.h), (13, 13));
        assert_eq!((mute_r.x, mute_r.y), (tab_r.right() - 13, tab_r.y));
        assert_eq!(
            hit_test(&collapsed, rect_center(mute_r).0, rect_center(mute_r).1),
            HitTarget::TabMute(2)
        );
        assert_eq!(
            hit_test(&collapsed, rect_center(tab_r).0, rect_center(tab_r).1),
            HitTarget::Tab(2)
        );
        assert_eq!(hit_test(&collapsed, tab_r.x + 4, tab_r.y + 4), HitTarget::Tab(2));

        // Pinned tabs suppress close_rect in both Left Rail and Top Tabs modes.
        for pos in [TabBarPosition::Left, TabBarPosition::Top] {
            let pinned = compute_layout_with_options(
                1280,
                720,
                1.0,
                true,
                false,
                None,
                &[1, 2],
                0,
                &workspaces,
                LayoutOptions {
                    tab_bar_position: pos,
                    pinned_tab_ids: vec![1],
                    ..LayoutOptions::default()
                },
            );
            assert_layout_invariants(&pinned);
            let &(_, _, close_pinned) = pinned.tab_rects.iter().find(|&&(id, _, _)| id == 1).unwrap();
            let &(_, _, close_normal) = pinned.tab_rects.iter().find(|&&(id, _, _)| id == 2).unwrap();
            assert!(close_pinned.is_empty(), "pinned tab must not expose close_rect in {pos:?}");
            assert!(!close_normal.is_empty(), "unpinned tab must keep close_rect in {pos:?}");
        }

        // Fullscreen suppresses split headers.
        let fs_split = compute_layout(1280, 720, 1.0, true, true, Some(0.5), &[1, 2], 0, &workspaces);
        assert!(fs_split.split_left_header.is_empty());
        assert!(fs_split.split_right_header.is_empty());
        assert_eq!(fs_split.primary_webview.y, 0);
        assert_eq!(fs_split.primary_webview.h, 720);
    }

    #[test]
    fn url_bookmark_star_places_inside_url_box_and_hits_before_url_box() {
        let workspaces = [1u64, 2, 3];
        for pos in [TabBarPosition::Left, TabBarPosition::Top] {
            for dpi in [1.0_f32, 1.5, 2.0] {
                let l = compute_layout_with_options(
                    1280,
                    720,
                    dpi,
                    true,
                    false,
                    None,
                    &[1, 2],
                    0,
                    &workspaces,
                    LayoutOptions {
                        tab_bar_position: pos,
                        show_bookmark_star: true,
                        ..LayoutOptions::default()
                    },
                );
                assert_layout_invariants(&l);
                assert!(!l.url_bookmark_btn.is_empty());
                assert!(rect_contains_rect(l.url_box, l.url_bookmark_btn));
                let (sx, sy) = rect_center(l.url_bookmark_btn);
                assert_eq!(
                    hit_test(&l, sx, sy),
                    HitTarget::UrlBookmark,
                    "star must hit before UrlBox in {pos:?} @ {dpi}x"
                );
                let (ux, uy) = (l.url_box.x + scale_px(32, dpi), l.url_box.y + l.url_box.h / 2);
                assert_eq!(hit_test(&l, ux, uy), HitTarget::UrlBox);
            }
        }

        // Disabled by default and hidden when url_box is narrower than 140 logical px.
        let default_l = compute_layout(1280, 720, 1.0, false, false, None, &[1], 0, &workspaces);
        assert!(default_l.url_bookmark_btn.is_empty());
        assert_eq!(
            compute_url_bookmark_btn(Rect::new(100, 5, 139, 26), 1.0, true),
            Rect::ZERO
        );
        assert!(!compute_url_bookmark_btn(Rect::new(100, 5, 140, 26), 1.0, true).is_empty());
    }

    #[test]
    fn wave1_html_fullscreen_uses_full_window_and_audio_mute_rects_sync() {
        let workspaces = [1u64, 2, 3];
        // HTML5 fullscreen suppresses split view (split_ratio = None) and occupies full window.
        let fs_html = compute_layout(1920, 1080, 1.0, true, true, None, &[1, 2], 0, &workspaces);
        assert_eq!(fs_html.primary_webview, Rect::new(0, 0, 1920, 1080));
        assert_eq!(fs_html.secondary_webview, None);
        assert_eq!(fs_html.split_divider, None);
        assert_eq!(fs_html.canvas_outer, Rect::new(0, 0, 1920, 1080));

        // Tab mute rect appears immediately when audio_tab_ids includes tab 2 and vanishes when cleared.
        let with_audio = compute_layout_with_options(
            1280,
            720,
            1.0,
            true,
            false,
            None,
            &[1, 2],
            0,
            &workspaces,
            LayoutOptions {
                audio_tab_ids: vec![2],
                ..LayoutOptions::default()
            },
        );
        assert_eq!(with_audio.tab_mute_rects.len(), 1);
        assert_eq!(with_audio.tab_mute_rects[0].0, 2);
        let (mx, my) = rect_center(with_audio.tab_mute_rects[0].1);
        assert_eq!(hit_test(&with_audio, mx, my), HitTarget::TabMute(2));

        let without_audio = compute_layout_with_options(
            1280,
            720,
            1.0,
            true,
            false,
            None,
            &[1, 2],
            0,
            &workspaces,
            LayoutOptions {
                audio_tab_ids: Vec::new(),
                ..LayoutOptions::default()
            },
        );
        assert!(without_audio.tab_mute_rects.is_empty());
        assert_ne!(hit_test(&without_audio, mx, my), HitTarget::TabMute(2));
    }

    #[test]
    fn wave3b_caption_flush_pinned_compact_split_headers_and_unclipped_scroll() {
        let workspaces = [1u64, 2, 3];

        // 1. Caption buttons in Left-Rail top_bar are flush with zero HTCAPTION seams.
        let l = compute_layout(1280, 720, 1.0, true, false, None, &[1, 2], 0, &workspaces);
        assert_layout_invariants(&l);
        assert_eq!(l.win_min_btn.right(), l.win_max_btn.x);
        assert_eq!(l.win_max_btn.right(), l.win_close_btn.x);
        assert_eq!(l.win_close_btn.right(), l.top_bar.right());

        // 2. Sidebar collapse animation (sidebar_expanded = false, override = 150 >= 130) stays expanded in layout.
        let collapsing = compute_layout_with_options(
            1280,
            720,
            1.0,
            false,
            false,
            None,
            &[1, 2],
            0,
            &workspaces,
            LayoutOptions {
                sidebar_width_override_logical: Some(150),
                ..LayoutOptions::default()
            },
        );
        assert_layout_invariants(&collapsing);
        assert!(!collapsing.tab_rects[0].2.is_empty(), "close button must stay present while width >= 130");
        assert_eq!(
            collapsing.workspace_rects[0].1.y,
            collapsing.workspace_rects[1].1.y,
            "workspaces must stay horizontal while width >= 130 during collapse"
        );

        // 3. Split headers hit-test as SplitHeaderLeft / SplitHeaderRight without stealing button clicks.
        for pos in [TabBarPosition::Left, TabBarPosition::Top] {
            let split_l = compute_layout_with_options(
                1280,
                720,
                1.0,
                true,
                false,
                Some(0.5),
                &[1, 2],
                0,
                &workspaces,
                LayoutOptions {
                    tab_bar_position: pos,
                    ..LayoutOptions::default()
                },
            );
            assert_layout_invariants(&split_l);
            assert_eq!(
                hit_test(&split_l, split_l.split_left_header.x + 8, split_l.split_left_header.y + 8),
                HitTarget::SplitHeaderLeft
            );
            assert_eq!(
                hit_test(&split_l, split_l.split_right_header.x + 8, split_l.split_right_header.y + 8),
                HitTarget::SplitHeaderRight
            );
            assert_eq!(
                hit_test(&split_l, rect_center(split_l.split_swap_btn).0, rect_center(split_l.split_swap_btn).1),
                HitTarget::SplitSwap
            );
            assert_eq!(
                hit_test(&split_l, rect_center(split_l.split_left_close).0, rect_center(split_l.split_left_close).1),
                HitTarget::SplitCloseLeft
            );
            assert_eq!(
                hit_test(&split_l, rect_center(split_l.split_right_close).0, rect_center(split_l.split_right_close).1),
                HitTarget::SplitCloseRight
            );
        }

        // 4. Compact pinned tabs (~38px) in Top Tabs + audio badge without close button.
        let top_pinned = compute_layout_with_options(
            1280,
            720,
            1.0,
            false,
            false,
            None,
            &[1, 2, 3],
            0,
            &workspaces,
            LayoutOptions {
                tab_bar_position: TabBarPosition::Top,
                pinned_tab_ids: vec![1],
                audio_tab_ids: vec![1, 2],
                ..LayoutOptions::default()
            },
        );
        assert_layout_invariants(&top_pinned);
        assert_eq!(top_pinned.tab_rects[0].1.w, TOP_TAB_PINNED_WIDTH_LOGICAL);
        assert!(top_pinned.tab_rects[0].2.is_empty());
        assert!(top_pinned.tab_rects[1].1.w >= 116);
        let &(_, pin_mute) = top_pinned.tab_mute_rects.iter().find(|&&(id, _)| id == 1).expect("pinned audio mute");
        assert_eq!(hit_test(&top_pinned, rect_center(pin_mute).0, rect_center(pin_mute).1), HitTarget::TabMute(1));

        // 5. Unclipped active-tab scroll target brings completely offscreen tabs into view in both modes.
        let many: Vec<TabId> = (1..=25).collect();
        let left_ov = compute_layout(1280, 420, 1.0, true, false, None, &many, 0, &workspaces);
        assert!(left_ov.max_tab_scroll > 0);
        assert!(left_ov.tab_rects.last().unwrap().1.is_empty());
        let scroll_last_left = compute_active_tab_scroll_target(&left_ov, &many, &[], 25, 0, 1.0);
        assert_eq!(scroll_last_left, left_ov.max_tab_scroll);
        let scroll_first_back = compute_active_tab_scroll_target(&left_ov, &many, &[], 1, scroll_last_left, 1.0);
        assert_eq!(scroll_first_back, 0);

        let pinned_subset = [1u64, 2u64];
        let top_ov = compute_layout_with_options(
            900,
            600,
            1.0,
            false,
            false,
            None,
            &many,
            0,
            &workspaces,
            LayoutOptions {
                tab_bar_position: TabBarPosition::Top,
                pinned_tab_ids: pinned_subset.to_vec(),
                ..LayoutOptions::default()
            },
        );
        assert!(top_ov.max_tab_scroll > 0);
        let scroll_last_top =
            compute_active_tab_scroll_target(&top_ov, &many, &pinned_subset, 25, 0, 1.0);
        assert_eq!(scroll_last_top, top_ov.max_tab_scroll);
        let scroll_pin_top =
            compute_active_tab_scroll_target(&top_ov, &many, &pinned_subset, 2, scroll_last_top, 1.0);
        assert!(scroll_pin_top < 60, "pinned tab 2 should scroll cleanly near start (got {scroll_pin_top})");
    }

    #[test]
    fn bookmarks_bar_layout_and_hit_test_in_left_rail_and_top_tabs() {
        let tabs = [1u64, 2];
        let workspaces = [1u64, 2];

        for pos in [TabBarPosition::Left, TabBarPosition::Top] {
            // Disabled by default -> empty bookmarks_bar.
            let off = compute_layout_with_options(
                1280,
                720,
                1.0,
                false,
                false,
                None,
                &tabs,
                0,
                &workspaces,
                LayoutOptions {
                    tab_bar_position: pos,
                    show_bookmarks_bar: false,
                    bookmark_bar_widths_logical: vec![100, 120],
                    ..LayoutOptions::default()
                },
            );
            assert!(off.bookmarks_bar.is_empty());
            assert!(off.bookmark_bar_items.is_empty());
            assert!(off.bookmarks_bar_overflow.is_empty());

            // Enabled with 0 bookmarks -> 30px strip directly below top_bar and above canvas_outer.
            let empty_on = compute_layout_with_options(
                1280,
                720,
                1.0,
                true,
                false,
                None,
                &tabs,
                0,
                &workspaces,
                LayoutOptions {
                    tab_bar_position: pos,
                    show_bookmarks_bar: true,
                    bookmark_bar_widths_logical: Vec::new(),
                    ..LayoutOptions::default()
                },
            );
            assert_eq!(empty_on.bookmarks_bar.h, BOOKMARKS_BAR_HEIGHT_LOGICAL);
            assert_eq!(empty_on.bookmarks_bar.y, empty_on.top_bar.bottom());
            assert_eq!(empty_on.canvas_outer.y, empty_on.bookmarks_bar.bottom());
            assert_eq!(empty_on.bookmarks_bar.x, empty_on.canvas_outer.x);
            assert_eq!(empty_on.bookmarks_bar.w, empty_on.canvas_outer.w);
            assert!(empty_on.bookmark_bar_items.is_empty());
            assert!(empty_on.bookmarks_bar_overflow.is_empty());
            assert_eq!(
                hit_test(
                    &empty_on,
                    empty_on.bookmarks_bar.x + 12,
                    empty_on.bookmarks_bar.y + 12
                ),
                HitTarget::None
            );

            // Enabled with a few fitting bookmarks -> no overflow button, exact hit targets.
            let fitting = compute_layout_with_options(
                1280,
                720,
                1.0,
                false,
                false,
                None,
                &tabs,
                0,
                &workspaces,
                LayoutOptions {
                    tab_bar_position: pos,
                    show_bookmarks_bar: true,
                    bookmark_bar_widths_logical: vec![
                        bookmark_chip_logical_width("GitHub"),
                        bookmark_chip_logical_width("Rust Documentation"),
                        bookmark_chip_logical_width("MDN"),
                    ],
                    ..LayoutOptions::default()
                },
            );
            assert_eq!(fitting.bookmark_bar_items.len(), 3);
            assert!(fitting.bookmarks_bar_overflow.is_empty());
            for &(idx, rect) in &fitting.bookmark_bar_items {
                assert!(rect.x >= fitting.bookmarks_bar.x);
                assert!(rect.right() <= fitting.bookmarks_bar.right());
                assert!(rect.y >= fitting.bookmarks_bar.y);
                assert!(rect.bottom() <= fitting.bookmarks_bar.bottom());
                assert_eq!(
                    hit_test(&fitting, rect.x + rect.w / 2, rect.y + rect.h / 2),
                    HitTarget::BookmarkBarItem(idx)
                );
            }

            // Overflowing bookmarks -> subset fits + overflow button hit-tests cleanly with zero overlap.
            let many_widths = vec![140; 20];
            let overflow = compute_layout_with_options(
                800,
                600,
                1.0,
                true,
                false,
                None,
                &tabs,
                0,
                &workspaces,
                LayoutOptions {
                    tab_bar_position: pos,
                    show_bookmarks_bar: true,
                    bookmark_bar_widths_logical: many_widths,
                    ..LayoutOptions::default()
                },
            );
            assert!(!overflow.bookmarks_bar_overflow.is_empty());
            assert!(overflow.bookmark_bar_items.len() < 20);
            assert!(!overflow.bookmark_bar_items.is_empty());
            let last_chip = overflow.bookmark_bar_items.last().unwrap().1;
            assert!(last_chip.right() < overflow.bookmarks_bar_overflow.x);
            let ov = overflow.bookmarks_bar_overflow;
            assert_eq!(
                hit_test(&overflow, ov.x + ov.w / 2, ov.y + ov.h / 2),
                HitTarget::BookmarkBarOverflow
            );

            // Fullscreen hides bookmarks bar completely.
            let fs = compute_layout_with_options(
                1280,
                720,
                1.0,
                false,
                true,
                None,
                &tabs,
                0,
                &workspaces,
                LayoutOptions {
                    tab_bar_position: pos,
                    show_bookmarks_bar: true,
                    bookmark_bar_widths_logical: vec![120; 5],
                    ..LayoutOptions::default()
                },
            );
            assert!(fs.bookmarks_bar.is_empty());
            assert!(fs.bookmark_bar_items.is_empty());
            assert!(fs.bookmarks_bar_overflow.is_empty());
            assert!(fs.bookmark_bar_overflow_idx.is_none());
        }
    }

    #[test]
    fn url_security_btn_hit_tests_before_url_box_and_expands_for_warning_pill() {
        let tabs = [1u64, 2];
        let workspaces = [1u64, 2];
        for pos in [TabBarPosition::Left, TabBarPosition::Top] {
            let normal = compute_layout_with_options(
                1280,
                720,
                1.0,
                true,
                false,
                None,
                &tabs,
                0,
                &workspaces,
                LayoutOptions {
                    tab_bar_position: pos,
                    show_bookmark_star: true,
                    url_security_pill_width_logical: 0,
                    ..LayoutOptions::default()
                },
            );
            assert!(!normal.url_security_btn.is_empty());
            assert!(rect_contains_rect(normal.url_box, normal.url_security_btn));
            assert!(normal.url_security_btn.right() < normal.url_bookmark_btn.x);
            let (sx, sy) = rect_center(normal.url_security_btn);
            assert_eq!(hit_test(&normal, sx, sy), HitTarget::UrlSecurity);
            let (ux, uy) = rect_center(normal.url_box);
            assert_eq!(hit_test(&normal, ux, uy), HitTarget::UrlBox);

            let warn = compute_layout_with_options(
                1280,
                720,
                1.0,
                true,
                false,
                None,
                &tabs,
                0,
                &workspaces,
                LayoutOptions {
                    tab_bar_position: pos,
                    show_bookmark_star: true,
                    url_security_pill_width_logical: 76,
                    ..LayoutOptions::default()
                },
            );
            assert!(
                warn.url_security_btn.w > normal.url_security_btn.w + 50,
                "warning pill should widen url_security_btn ({:?}): warn={} normal={}",
                pos,
                warn.url_security_btn.w,
                normal.url_security_btn.w
            );
            assert!(warn.url_security_btn.right() < warn.url_bookmark_btn.x);
            let (wx, wy) = rect_center(warn.url_security_btn);
            assert_eq!(hit_test(&warn, wx, wy), HitTarget::UrlSecurity);

            // Overflow index tracks exact first overflowing bookmark slot.
            let ov = compute_layout_with_options(
                760,
                600,
                1.0,
                false,
                false,
                None,
                &tabs,
                0,
                &workspaces,
                LayoutOptions {
                    tab_bar_position: pos,
                    show_bookmarks_bar: true,
                    bookmark_bar_widths_logical: vec![120; 15],
                    ..LayoutOptions::default()
                },
            );
            assert_eq!(ov.bookmark_bar_overflow_idx, Some(ov.bookmark_bar_items.len()));
            assert!(bookmark_folder_chip_logical_width("Geliştirme") >= 64);
        }

        // Private mode reserves 48px for the "Gizli" badge, matching draw_url_box's pill threshold.
        let tight_url_box = Rect::new(100, 5, 195, 26);
        let normal_sec = compute_url_security_btn(tight_url_box, 1.0, 76, Rect::ZERO, false);
        let private_sec = compute_url_security_btn(tight_url_box, 1.0, 76, Rect::ZERO, true);
        // Normal (195px): text_x(129) + 76 + 32 = 237 < right_limit(286) -> expanded pill (104px).
        assert_eq!(normal_sec.w, 104);
        // Private (195px): right_limit(286 - 48 = 238), 237 < 238? Wait: 237 < 238 is true for 195;
        // at 194px: text_x(129) + 76 + 32 = 237 == right_limit(285 - 48 = 237) -> collapses to 22px!
        let boundary_box = Rect::new(100, 5, 194, 26);
        let normal_boundary = compute_url_security_btn(boundary_box, 1.0, 76, Rect::ZERO, false);
        let private_boundary = compute_url_security_btn(boundary_box, 1.0, 76, Rect::ZERO, true);
        assert_eq!(normal_boundary.w, 104);
        assert_eq!(private_boundary.w, 22);
        assert_eq!(private_sec.w, 104);
    }

    #[test]
    fn wave3_url_reader_media_hub_and_collapsible_tab_groups_layout_and_hit_test() {
        let tabs = [1u64, 2, 3];
        let workspaces = [1u64, 2];

        for pos in [TabBarPosition::Left, TabBarPosition::Top] {
            // 1. UrlReader button sits left of url_bookmark_btn and takes priority over UrlBox.
            let with_reader = compute_layout_with_options(
                1280,
                720,
                1.0,
                true,
                false,
                None,
                &tabs,
                0,
                &workspaces,
                LayoutOptions {
                    tab_bar_position: pos,
                    show_bookmark_star: true,
                    show_reader_btn: true,
                    show_media_hub: true,
                    ..LayoutOptions::default()
                },
            );
            assert!(
                !with_reader.url_reader_btn.is_empty(),
                "url_reader_btn should be visible on wide window ({pos:?})"
            );
            assert!(with_reader.url_reader_btn.right() <= with_reader.url_bookmark_btn.x);
            assert!(with_reader.url_security_btn.right() < with_reader.url_reader_btn.x);
            let (rx, ry) = rect_center(with_reader.url_reader_btn);
            assert_eq!(hit_test(&with_reader, rx, ry), HitTarget::UrlReader);

            // 2. MediaHub button appears dynamically when show_media_hub is true.
            assert!(
                !with_reader.media_hub_btn.is_empty(),
                "media_hub_btn should be visible when show_media_hub is true ({pos:?})"
            );
            let (mx, my) = rect_center(with_reader.media_hub_btn);
            assert_eq!(hit_test(&with_reader, mx, my), HitTarget::MediaHub);
            assert!(
                with_reader.url_box.right() <= with_reader.media_hub_btn.x,
                "url_box must not overlap media_hub_btn ({pos:?})"
            );

            let without_extras = compute_layout_with_options(
                1280,
                720,
                1.0,
                true,
                false,
                None,
                &tabs,
                0,
                &workspaces,
                LayoutOptions {
                    tab_bar_position: pos,
                    show_bookmark_star: true,
                    show_reader_btn: false,
                    show_media_hub: false,
                    ..LayoutOptions::default()
                },
            );
            assert!(without_extras.url_reader_btn.is_empty());
            assert!(without_extras.media_hub_btn.is_empty());

            // 3. Expanded & collapsed TabGroup headers + member tab visibility.
            let expanded = compute_layout_with_options(
                1280,
                720,
                1.0,
                true,
                false,
                None,
                &tabs,
                0,
                &workspaces,
                LayoutOptions {
                    tab_bar_position: pos,
                    tab_groups: vec![LayoutTabGroup {
                        id: 10,
                        name: "PR #42".to_string(),
                        collapsed: false,
                        tab_count: 2,
                    }],
                    tab_group_memberships: vec![(1, 10), (2, 10)],
                    ..LayoutOptions::default()
                },
            );
            assert_eq!(expanded.tab_rects.len(), tabs.len());
            assert_eq!(expanded.tab_group_rects.len(), 1);
            let (gid, grect) = expanded.tab_group_rects[0];
            assert_eq!(gid, 10);
            assert!(!grect.is_empty());
            let (gx, gy) = rect_center(grect);
            assert_eq!(hit_test(&expanded, gx, gy), HitTarget::TabGroupHeader(10));
            assert!(!expanded.tab_rects[0].1.is_empty());
            assert!(!expanded.tab_rects[1].1.is_empty());
            assert!(!expanded.tab_rects[2].1.is_empty());

            let collapsed = compute_layout_with_options(
                1280,
                720,
                1.0,
                true,
                false,
                None,
                &tabs,
                2,
                &workspaces,
                LayoutOptions {
                    tab_bar_position: pos,
                    tab_groups: vec![LayoutTabGroup {
                        id: 10,
                        name: "PR #42".to_string(),
                        collapsed: true,
                        tab_count: 2,
                    }],
                    tab_group_memberships: vec![(1, 10), (2, 10)],
                    ..LayoutOptions::default()
                },
            );
            assert_eq!(collapsed.tab_rects.len(), tabs.len());
            assert_eq!(collapsed.tab_group_rects.len(), 1);
            let (cgx, cgy) = rect_center(collapsed.tab_group_rects[0].1);
            assert_eq!(hit_test(&collapsed, cgx, cgy), HitTarget::TabGroupHeader(10));
            assert!(
                collapsed.tab_rects[0].1.is_empty() && collapsed.tab_rects[1].1.is_empty(),
                "collapsed group members should have Rect::ZERO ({pos:?})"
            );
            assert!(
                !collapsed.tab_rects[2].1.is_empty(),
                "ungrouped tab should remain visible when group is collapsed ({pos:?})"
            );
        }

        // Narrow URL box hides UrlReader cleanly so URL text never collapses.
        assert!(
            compute_url_reader_btn(Rect::new(0, 0, 140, 26), 1.0, true, Rect::ZERO, false)
                .is_empty()
        );
    }

    #[test]
    fn active_tab_scroll_target_accounts_for_group_headers_and_collapsed_tabs() {
        let tabs: Vec<TabId> = (1..=16).collect();
        let workspaces = [1u64];
        let collapsed_groups = vec![LayoutTabGroup {
            id: 1,
            name: "Hidden".to_string(),
            collapsed: true,
            tab_count: 6,
        }];
        let expanded_groups = vec![LayoutTabGroup {
            id: 1,
            name: "Expanded".to_string(),
            collapsed: false,
            tab_count: 6,
        }];
        let memberships: Vec<(TabId, u64)> = (1..=6).map(|id| (id, 1)).collect();

        // Compact 1280x420 window guarantees Left Rail overflows and scrolls.
        let collapsed_layout = compute_layout_with_options(
            1280,
            420,
            1.0,
            true,
            false,
            None,
            &tabs,
            0,
            &workspaces,
            LayoutOptions {
                tab_bar_position: TabBarPosition::Left,
                tab_groups: collapsed_groups.clone(),
                tab_group_memberships: memberships.clone(),
                ..LayoutOptions::default()
            },
        );
        assert!(collapsed_layout.max_tab_scroll > 0);
        // Tab 7 is the first ungrouped tab after a collapsed 6-tab group -> sits right after
        // the single group header near y=0, so starting from scroll=max_tab_scroll must pull back near 0!
        let with_collapsed = compute_active_tab_scroll_target_with_groups(
            &collapsed_layout,
            &tabs,
            &[],
            &collapsed_groups,
            &memberships,
            7,
            collapsed_layout.max_tab_scroll,
            1.0,
        );
        assert!(
            with_collapsed < 60,
            "expected scroll near top when preceding group is collapsed, got {with_collapsed}"
        );

        let expanded_layout = compute_layout_with_options(
            1280,
            420,
            1.0,
            true,
            false,
            None,
            &tabs,
            0,
            &workspaces,
            LayoutOptions {
                tab_bar_position: TabBarPosition::Left,
                tab_groups: expanded_groups.clone(),
                tab_group_memberships: memberships.clone(),
                ..LayoutOptions::default()
            },
        );
        let plain_layout = compute_layout_with_options(
            1280,
            420,
            1.0,
            true,
            false,
            None,
            &tabs,
            0,
            &workspaces,
            LayoutOptions {
                tab_bar_position: TabBarPosition::Left,
                ..LayoutOptions::default()
            },
        );
        let expanded_scroll = compute_active_tab_scroll_target_with_groups(
            &expanded_layout,
            &tabs,
            &[],
            &expanded_groups,
            &memberships,
            16,
            0,
            1.0,
        );
        let plain_scroll = compute_active_tab_scroll_target(
            &plain_layout,
            &tabs,
            &[],
            16,
            0,
            1.0,
        );
        assert!(
            expanded_scroll > plain_scroll,
            "expanded group header should increase scroll offset ({expanded_scroll} vs {plain_scroll})"
        );
    }
}
