use std::mem::size_of;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    HWND, LPARAM, POINT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE,
    TRACKMOUSEEVENT, VK_CONTROL,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, IsIconic, IsZoomed, KillTimer, LoadCursorW, PostMessageW, SetCursor, IDC_HAND,
    IDC_SIZEALL, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, WM_CLOSE,
};

use crate::adblock_engine::AdblockService;
use crate::config::{
    atomic_write_bytes_no_sync, canonical_internal_url, is_internal_url, AnimationSpeed,
    CRASH_PAGE_URL, DOWNLOADS_PAGE_URL, HOME_PAGE_URL, PASSWORDS_PAGE_URL, SETTINGS_PAGE_URL,
};
use crate::home_page::{self, HomeBridgeMessage};
use crate::internal_pages::{
    self,
    InternalPageMessage,
};
use crate::platform::webview::{is_about_blank_url, WebViewContextMenuAction, WebViewEvent};
use crate::session::{
    SplitPane, TabId, TabLifecycleState,
};
use crate::ui::anim::ChromeMotionState;
use crate::ui::layout::{
    hit_test, scale_px, split_ratio_from_x,
    HitTarget, Rect, TAB_ROW_HEIGHT_LOGICAL,
};
use crate::ui::BookmarkBarSlot;
use crate::ui::popups::{
    compute_screenshot_preview_anchor, popover_preferred_size, PopupAction, PopupKind,
    ScreenshotPreviewModel,
};
use crate::ui::renderer::{
    decode_favicon_pixmap, tab_favicon_slot_px,
};
use crate::url_input::{extract_domain, resolve_omnibox_with_custom};

use super::actions::{
    apply_history_url_change, favicon_source_matches_tab, should_detach_tab_drag,
    should_intercept_webview_accelerator, shortcut_to_action_with_char, split_pane_for_tab,
    step_history_if_about_blank_home, BrowserAction,
};

const TIMER_ID_MAINTENANCE: usize = 1;

use super::app_core::*;
use super::internal_bridge::is_message_allowed_for_route;
use super::win32_helpers::*;

impl BrowserApp {
    pub(super) fn drain_webview_events(&mut self) {
        // Clear coalesced wake flag BEFORE draining so any event arriving concurrently re-arms it.
        self.webview_wake_pending.store(false, Ordering::SeqCst);
        self.webview.poll_internal();
        self.drain_bg_jobs();
        let mut needs_paint = false;
        let mut pending_fs: Option<(TabId, bool)> = None;
        let mut pending_actions: Vec<BrowserAction> = Vec::new();
        let mut new_tabs: Vec<String> = Vec::new();
        let mut close_tabs: Vec<TabId> = Vec::new();
        let mut home_messages: Vec<(TabId, HomeBridgeMessage)> = Vec::new();
        let mut internal_messages: Vec<(TabId, &'static str, InternalPageMessage)> = Vec::new();
        let mut dl_dom_pushes: std::collections::HashMap<i64, (Option<u8>, u64, Option<u64>)> =
            std::collections::HashMap::new();
        let mut incoming_permissions: Vec<(u64, TabId, String, String)> = Vec::new();
        let mut expired_permissions: Vec<u64> = Vec::new();
        let mut slept_tabs: Vec<TabId> = Vec::new();
        let mut context_menu_actions: Vec<(TabId, WebViewContextMenuAction)> = Vec::new();
        let mut pw_capture_candidates: Vec<(TabId, String, String, String, String)> = Vec::new();
        let mut refresh_dl_popover = false;
        let mut dl_popover_dirty = false;
        let mut refresh_pw_badge = false;
        let mut browser_exited = false;
        let now_ms = now_epoch_ms();

        while let Ok(ev) = self.event_rx.try_recv() {
            match ev {
                WebViewEvent::EnvironmentReady { .. } => {
                    self.request_ram_sample();
                    needs_paint = true;
                }
                WebViewEvent::EnvironmentFailed(err) => {
                    self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                        title: "WebView2 Hatası".to_string(),
                        text: format!(
                            "WebView2 motoru başlatılamadı.\n\nLütfen Microsoft Edge WebView2 Runtime kurulu olduğundan emin olun.\n\nAyrıntı: {err}"
                        ),
                        is_error: true,
                    });
                    needs_paint = true;
                }
                WebViewEvent::TabReady(tab_id) => {
                    if !self.is_private && !self.profile_permissions_synced {
                        self.profile_permissions_synced = true;
                        for (origin, perms) in &self.settings.site_permissions {
                            for (perm, &allowed) in perms {
                                self.webview
                                    .set_profile_permission_state(origin, perm, allowed);
                            }
                        }
                    }
                    let is_visible = self.session.visible_tab_ids().contains(&tab_id);
                    if let Some(tab) = self.session.tab_mut(tab_id) {
                        tab.lifecycle = if is_visible {
                            TabLifecycleState::Active
                        } else {
                            TabLifecycleState::BackgroundLive
                        };
                    }
                    if is_visible {
                        self.webview.refresh_tab_corner_rgn(tab_id);
                    }
                    if tab_id == self.session.focused_tab_id() {
                        self.focus_active_webview_if_unobscured();
                    }
                    needs_paint = true;
                }
                WebViewEvent::TabFailed(tab_id, _err) => {
                    if let Some(tab) = self.session.tab_mut(tab_id) {
                        tab.lifecycle = TabLifecycleState::Sleeping;
                    }
                    needs_paint = true;
                }
                WebViewEvent::TabFocused(tab_id) => {
                    let split = self.session.active_workspace().split;
                    if let Some(pane) = split_pane_for_tab(split, tab_id) {
                        if split.is_some_and(|s| s.focused != pane) {
                            let prev_focused = self.session.focused_tab_id();
                            self.clear_find_highlights_if_open(prev_focused);
                            self.session.focus_split_pane(pane);
                            self.reset_find_match_count_if_visible();
                            self.sync_url_display();
                            self.refresh_password_match_cache();
                            self.refresh_bookmark_star_state();
                            self.sync_layout_and_views();
                            self.sync_status_pill();
                            needs_paint = true;
                        }
                    }
                }
                WebViewEvent::TitleChanged(tab_id, title) => {
                    let mut update_url = None;
                    if let Some(tab) = self.session.tab_mut(tab_id) {
                        if !title.trim().is_empty() {
                            tab.title = title;
                            if !self.is_private && extract_domain(&tab.url).is_some() {
                                update_url = Some(tab.url.clone());
                            }
                        }
                    }
                    if let Some(url) = update_url {
                        if let (Some(ref db), Some(tab)) = (&self.db, self.session.tab(tab_id)) {
                            let _ = db.update_history_title(&url, &tab.title);
                        }
                    }
                    needs_paint = true;
                }
                WebViewEvent::UrlChanged(tab_id, url) => {
                    let pending_dir = self.pending_nav_dir.get(&tab_id).copied();
                    let pending_jump_idx = self.pending_history_jump.get(&tab_id).copied();
                    let mut changed_url = None;
                    let mut old_url = String::new();
                    let mut rerender_route: Option<&'static str> = None;
                    let mut consume_pending_dir = false;
                    let mut consume_pending_jump = false;
                    if let Some(tab) = self.session.tab_mut(tab_id) {
                        old_url = tab.url.clone();
                        let trimmed = url.trim();
                        if step_history_if_about_blank_home(
                            &mut tab.history,
                            trimmed,
                            pending_dir,
                        ) {
                            let route = canonical_internal_url(tab.history.current())
                                .unwrap_or(HOME_PAGE_URL);
                            tab.url = route.to_string();
                            tab.title = Self::internal_page_title(route).to_string();
                            tab.form_dirty = false;
                            changed_url = Some(route.to_string());
                            rerender_route = Some(route);
                            consume_pending_dir = true;
                            consume_pending_jump = true;
                        } else if !is_about_blank_url(trimmed) {
                            let old_base = old_url.split('#').next().unwrap_or(&old_url);
                            let new_base = trimmed.split('#').next().unwrap_or(trimmed);
                            if old_base != new_base {
                                tab.form_dirty = false;
                            }
                            tab.url = trimmed.to_string();
                            apply_history_url_change(
                                &mut tab.history,
                                trimmed,
                                pending_dir,
                                pending_jump_idx,
                            );
                            changed_url = Some(trimmed.to_string());
                            consume_pending_dir = true;
                        }
                    }
                    if consume_pending_dir {
                        self.pending_nav_dir.remove(&tab_id);
                    }
                    if consume_pending_jump {
                        self.pending_history_jump.remove(&tab_id);
                    }
                    if let Some(ref u) = changed_url {
                        if u.as_str() != old_url.as_str() {
                            self.session_dirty = true;
                            let old_base = old_url.split('#').next().unwrap_or(&old_url);
                            let new_base = u.split('#').next().unwrap_or(u);
                            if old_base != new_base {
                                self.reader_mode_tabs.remove(&tab_id);
                            }
                        }
                        let _ = self.apply_site_zoom_if_host_changed(tab_id, &old_url, u);
                    }
                    if let Some(route) = rerender_route {
                        self.loaded_home_tabs.insert(tab_id);
                        self.tab_favicons.remove(&tab_id);
                        let html = self.render_internal_page(route, tab_id);
                        self.webview.navigate_to_html(tab_id, &html);
                    } else if let Some(ref u) = changed_url {
                        if !is_internal_url(u) {
                            self.loaded_home_tabs.remove(&tab_id);
                        }
                        self.load_tab_favicon_from_cache(tab_id, u);
                        let title = self
                            .session
                            .tab(tab_id)
                            .map(|t| t.title.clone())
                            .unwrap_or_default();
                        self.record_history_visit_if_needed(tab_id, u, &title, now_ms);
                    }
                    if tab_id == self.session.focused_tab_id() {
                        self.sync_url_display();
                        self.recompute_chrome_layout_only();
                        refresh_pw_badge = true;
                    }
                    needs_paint = true;
                }
                WebViewEvent::LoadingChanged(tab_id, loading) => {
                    if loading {
                        self.reader_mode_tabs.remove(&tab_id);
                    }
                    if let Some(tab) = self.session.tab_mut(tab_id) {
                        tab.is_loading = loading;
                        if loading {
                            tab.tls_valid = None;
                            tab.form_dirty = false;
                        }
                    }
                    let anim_on = self.popup_animations_enabled();
                    if loading {
                        let initial = if anim_on { 0.12 } else { 0.45 };
                        self.tab_loading_progress
                            .entry(tab_id)
                            .and_modify(|lb| {
                                if lb.fade_elapsed.is_some() {
                                    lb.progress = initial;
                                    lb.fade_elapsed = None;
                                } else {
                                    lb.progress = lb.progress.max(initial);
                                }
                            })
                            .or_insert(TabLoadBarState {
                                progress: initial,
                                fade_elapsed: None,
                            });
                        if tab_id == self.session.focused_tab_id() {
                            self.ensure_anim_timer();
                        }
                    } else if anim_on && tab_id == self.session.focused_tab_id() {
                        if let Some(lb) = self.tab_loading_progress.get_mut(&tab_id) {
                            if lb.fade_elapsed.is_none() {
                                lb.progress = 1.0;
                                lb.fade_elapsed = Some(0.0);
                            }
                        }
                        self.ensure_anim_timer();
                    } else {
                        self.tab_loading_progress.remove(&tab_id);
                    }
                    needs_paint = true;
                }
                WebViewEvent::NavigationCompleted {
                    tab_id,
                    ok,
                    error_status: _,
                } => {
                    self.pending_nav_dir.remove(&tab_id);
                    self.pending_history_jump.remove(&tab_id);
                    if let Some(tab) = self.session.tab_mut(tab_id) {
                        tab.is_loading = false;
                        if !tab
                            .url
                            .get(..8)
                            .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
                        {
                            tab.tls_valid = None;
                        }
                    }
                    if self.popup_animations_enabled() && tab_id == self.session.focused_tab_id() {
                        if let Some(lb) = self.tab_loading_progress.get_mut(&tab_id) {
                            if lb.fade_elapsed.is_none() {
                                lb.progress = 1.0;
                                lb.fade_elapsed = Some(0.0);
                            }
                        }
                        self.ensure_anim_timer();
                    } else {
                        self.tab_loading_progress.remove(&tab_id);
                    }
                    if ok {
                        if let Some((url, title)) = self
                            .session
                            .tab(tab_id)
                            .map(|t| (t.url.clone(), t.title.clone()))
                        {
                            self.record_history_visit_if_needed(tab_id, &url, &title, now_ms);
                        }
                    }
                    if tab_id == self.session.focused_tab_id() {
                        self.sync_url_display();
                    }
                    if ok {
                        if let Some((target_tid, section_id)) = self.pending_settings_focus_section {
                            if target_tid == tab_id
                                && self.session.tab(tab_id).is_some_and(|t| {
                                    canonical_internal_url(&t.url) == Some(SETTINGS_PAGE_URL)
                                })
                            {
                                self.pending_settings_focus_section = None;
                                self.scroll_settings_tab_to_section(tab_id, section_id);
                            }
                        }
                    }
                    needs_paint = true;
                }
                WebViewEvent::SecurityStateChanged { tab_id, tls_valid } => {
                    if let Some(tab) = self.session.tab_mut(tab_id) {
                        tab.tls_valid = Some(tls_valid);
                    }
                    if tab_id == self.session.focused_tab_id() {
                        self.recompute_chrome_layout_only();
                    }
                    needs_paint = true;
                }
                WebViewEvent::ProcessCrashed { tab_id, kind } => {
                    if kind == "unresponsive" {
                        if tab_id == self.session.focused_tab_id()
                            || self.session.visible_tab_ids().contains(&tab_id)
                        {
                            self.show_toast(
                                "Sayfa geçici olarak yanıt vermiyor — bekleyebilir veya F5 ile yenileyebilirsiniz.",
                            );
                        }
                        continue;
                    }
                    let cur_url = self
                        .session
                        .tab(tab_id)
                        .map(|t| t.url.clone())
                        .unwrap_or_default();
                    if cur_url != CRASH_PAGE_URL {
                        self.crashed_tab_info.insert(
                            tab_id,
                            (cur_url, format!("Süreç sonlandı ({kind})")),
                        );
                    } else if let Some(info) = self.crashed_tab_info.get_mut(&tab_id) {
                        info.1 = format!("Süreç sonlandı ({kind})");
                    }
                    if let Some(tab) = self.session.tab_mut(tab_id) {
                        tab.crashed = true;
                        tab.is_loading = false;
                        tab.url = CRASH_PAGE_URL.to_string();
                        tab.title = "Sekme Hata Verdi".to_string();
                    }
                    if kind == "browser" {
                        browser_exited = true;
                    } else {
                        self.loaded_home_tabs.insert(tab_id);
                        let html = self.render_internal_page(CRASH_PAGE_URL, tab_id);
                        self.webview.navigate_to_html(tab_id, &html);
                    }
                    if tab_id == self.session.focused_tab_id() {
                        self.sync_url_display();
                    }
                    needs_paint = true;
                }
                WebViewEvent::TabUnresponsive(tab_id) => {
                    if tab_id == self.session.focused_tab_id()
                        || self.session.visible_tab_ids().contains(&tab_id)
                    {
                        self.show_toast(
                            "Sayfa geçici olarak yanıt vermiyor — bekleyebilir veya F5 ile yenileyebilirsiniz.",
                        );
                    }
                }
                WebViewEvent::BrowserProcessExited => {
                    browser_exited = true;
                }
                WebViewEvent::CloseTabRequested(tab_id) => {
                    close_tabs.push(tab_id);
                }
                WebViewEvent::StatusTextChanged(tab_id, text) => {
                    if text.trim().is_empty() {
                        self.tab_status_text.remove(&tab_id);
                    } else {
                        self.tab_status_text.insert(tab_id, text);
                    }
                    if tab_id == self.session.focused_tab_id() {
                        self.sync_status_pill();
                    }
                }
                WebViewEvent::PermissionSeen {
                    tab_id: _,
                    origin,
                    permission,
                } => {
                    // Track seen origin/permission transiently; do NOT auto-persist ALLOW before user choice.
                    self.seen_permissions.insert((origin, permission));
                }
                WebViewEvent::PermissionRequested {
                    request_id,
                    tab_id,
                    origin,
                    permission,
                } => {
                    incoming_permissions.push((request_id, tab_id, origin, permission));
                }
                WebViewEvent::PermissionExpired(request_id) => {
                    expired_permissions.push(request_id);
                }
                WebViewEvent::DownloadProgress {
                    download_id,
                    bytes_received,
                    total_bytes,
                } => {
                    if let Some(track) = self.download_rows.get_mut(&download_id) {
                        track.bytes_received = bytes_received.max(0) as u64;
                        track.total_bytes = total_bytes.filter(|&t| t > 0).map(|t| t as u64);
                        if let Some(db_id) = track.db_row_id {
                            let pct = track.total_bytes.filter(|&tot| tot > 0).map(|tot| {
                                ((track.bytes_received.saturating_mul(100)) / tot).min(100) as u8
                            });
                            dl_dom_pushes.insert(db_id, (pct, track.bytes_received, track.total_bytes));
                        }
                    }
                    dl_popover_dirty = true;
                    if self.has_indeterminate_downloads() {
                        self.ensure_anim_timer();
                    }
                    needs_paint = true;
                }
                WebViewEvent::AudioStateChanged(tab_id, playing) => {
                    let changed = self.session.tab_mut(tab_id).is_some_and(|tab| {
                        if tab.playing_audio != playing {
                            tab.playing_audio = playing;
                            true
                        } else {
                            false
                        }
                    });
                    if changed {
                        self.sync_layout_and_views();
                        if matches!(self.last_popover_kind, Some(PopupKind::MediaHubPopover))
                            && self.popup_open_flag.get()
                        {
                            let data = self.build_popover_data(None, Vec::new(), false, false);
                            self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                                only_kind: Some(PopupKind::MediaHubPopover),
                                data,
                                theme_id: self.settings.theme,
                                dpi_scale: self.dpi_scale,
                            });
                        }
                        needs_paint = true;
                    }
                }
                WebViewEvent::FullscreenChanged(tab_id, entering) => {
                    if self.session.visible_tab_ids().contains(&tab_id)
                        || (!entering && self.html_fullscreen)
                    {
                        pending_fs = Some((tab_id, entering));
                    }
                }
                WebViewEvent::AcceleratorKey {
                    vk,
                    ctrl,
                    shift,
                    alt,
                    alt_gr,
                    mapped_char,
                } => {
                    if let Some(action) = shortcut_to_action_with_char(
                        vk,
                        ctrl,
                        shift,
                        alt,
                        alt_gr,
                        mapped_char,
                    ) {
                        if should_intercept_webview_accelerator(action) {
                            pending_actions.push(action);
                        }
                    }
                }
                WebViewEvent::AdBlocked(tab_id) => {
                    if let Some(tab) = self.session.tab_mut(tab_id) {
                        tab.blocked_count = tab.blocked_count.saturating_add(1);
                    }
                    if tab_id == self.session.focused_tab_id() {
                        let can_paint_now = self.last_shield_paint.is_none_or(|t| {
                            t.elapsed() >= Duration::from_millis(u64::from(SHIELD_THROTTLE_MS))
                        });
                        if can_paint_now {
                            self.last_shield_paint = Some(Instant::now());
                            self.shield_paint_pending = false;
                            self.invalidate_rect(self.layout.shield_btn);
                        } else if !self.shield_paint_pending {
                            self.shield_paint_pending = true;
                            self.deferred_ops.push(DeferredWinOp::ArmShieldThrottleTimer);
                        }
                    }
                }
                WebViewEvent::OpenNewTab(url) => {
                    new_tabs.push(url);
                }
                WebViewEvent::DownloadState {
                    download_id,
                    tab_id,
                    url,
                    filename,
                    dest_path,
                    state,
                } => {
                    let is_active = state == "in_progress" || state == "paused";
                    let completed_filename = (state == "completed").then(|| filename.clone());
                    let prev_track = self.download_rows.get(&download_id);
                    let mut db_row_id = prev_track.and_then(|t| t.db_row_id);
                    let mut tracked_received = prev_track.map(|p| p.bytes_received).unwrap_or(0);
                    let mut tracked_total = prev_track.and_then(|p| p.total_bytes);
                    if state == "completed" && !is_unc_or_network_path(&dest_path) {
                        if let Ok(meta) = std::fs::metadata(&dest_path) {
                            let file_len = meta.len();
                            self.download_size_cache
                                .borrow_mut()
                                .insert(dest_path.clone(), Some(file_len));
                            if file_len > 0 && (tracked_received == 0 || tracked_received < file_len) {
                                tracked_received = file_len;
                            }
                            if tracked_total.is_none() && file_len > 0 {
                                tracked_total = Some(file_len);
                            }
                        }
                    }
                    if !self.is_private {
                        if let Some(ref db) = self.db {
                            if let Some(row_id) = db_row_id {
                                let _ = db.update_download_details(
                                    row_id,
                                    &filename,
                                    &dest_path,
                                    &state,
                                );
                                if !is_active || state == "paused" {
                                    let _ = db.update_download_progress(
                                        row_id,
                                        tracked_received as i64,
                                        tracked_total.map(|t| t as i64),
                                    );
                                }
                            } else if let Ok(row_id) = db.record_download(
                                &url,
                                &filename,
                                &dest_path,
                                &state,
                                now_ms as i64,
                            ) {
                                db_row_id = Some(row_id);
                                if tracked_received > 0 || tracked_total.is_some() {
                                    let _ = db.update_download_progress(
                                        row_id,
                                        tracked_received as i64,
                                        tracked_total.map(|t| t as i64),
                                    );
                                }
                            }
                        }
                    }
                    if is_active {
                        self.has_any_downloads = true;
                        self.download_rows.insert(
                            download_id,
                            DownloadTrack {
                                tab_id,
                                db_row_id,
                                filename,
                                dest_path,
                                status: state,
                                in_progress: true,
                                bytes_received: tracked_received,
                                total_bytes: tracked_total,
                            },
                        );
                    } else {
                        self.download_rows.remove(&download_id);
                        if self.is_private {
                            super::app_popups::push_private_completed_download(
                                &mut self.private_completed_downloads,
                                PrivateDownloadRecord {
                                    download_id,
                                    filename,
                                    dest_path,
                                    status: state,
                                },
                            );
                        }
                        self.has_any_downloads = true;
                    }
                    let any_active = self
                        .download_rows
                        .values()
                        .any(|t| t.tab_id == tab_id && t.in_progress);
                    if let Some(tab) = self.session.tab_mut(tab_id) {
                        tab.active_download = any_active;
                    }
                    refresh_dl_popover = true;
                    if let Some(done_name) = completed_filename {
                        self.show_toast(format!("İndirme tamamlandı: {done_name}"));
                        self.downloads_completed_until =
                            Some(Instant::now() + Duration::from_secs(5));
                        self.ensure_anim_timer();
                    } else if is_active && self.has_indeterminate_downloads() {
                        self.ensure_anim_timer();
                    }
                    self.sync_layout_and_views();
                    self.refresh_open_internal_tabs(Some(DOWNLOADS_PAGE_URL));
                    needs_paint = true;
                }
                WebViewEvent::PreviewCaptured(tab_id, path) => {
                    if let Some(tab) = self.session.tab_mut(tab_id) {
                        tab.preview_path = Some(path.to_string_lossy().to_string());
                    }
                }
                WebViewEvent::ScreenshotCaptured {
                    tab_id: _,
                    path,
                    ok,
                    error,
                    preview_rgba,
                } => {
                    if ok {
                        let filename = std::path::Path::new(&path)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("ekran-goruntusu.png")
                            .to_string();
                        let (preview_w, preview_h, preview_pixels) =
                            preview_rgba.unwrap_or((0, 0, Vec::new()));
                        let kind = PopupKind::ScreenshotPreview(ScreenshotPreviewModel {
                            path,
                            filename,
                            preview_w,
                            preview_h,
                            preview_rgba: preview_pixels.into(),
                        });
                        self.set_last_popover_kind(Some(kind.clone()));
                        let data = self.build_popover_data(None, Vec::new(), false, false);
                        let (pref_w, pref_h) = popover_preferred_size(&kind, &data, self.dpi_scale);
                        let vp = self.focused_webview_rect();
                        let target_vp = if !vp.is_empty() {
                            vp
                        } else {
                            Rect::new(0, 0, self.client_w, self.client_h)
                        };
                        let anchor_client = compute_screenshot_preview_anchor(
                            target_vp,
                            pref_w,
                            pref_h,
                            self.dpi_scale,
                        );
                        let screen_rect = client_rect_to_screen(self.hwnd, anchor_client);
                        self.deferred_ops.push(DeferredWinOp::ShowPopover {
                            kind,
                            screen_rect,
                            data,
                            theme_id: self.settings.theme,
                            dpi_scale: self.dpi_scale,
                        });
                    } else {
                        let msg = error
                            .unwrap_or_else(|| "Ekran görüntüsü alınamadı.".to_string());
                        self.show_toast(msg);
                    }
                }
                WebViewEvent::FaviconCaptured {
                    tab_id,
                    source_url,
                    png_bytes,
                } => {
                    if !png_bytes.is_empty() && png_bytes.len() <= MAX_FAVICON_CACHE_BYTES {
                        let tab_url = self.session.tab(tab_id).map(|t| t.url.clone());
                        if let Some(url) = tab_url {
                            if url != HOME_PAGE_URL
                                && url != "about:blank"
                                && favicon_source_matches_tab(&source_url, &url)
                            {
                                let icon_px = tab_favicon_slot_px(self.dpi_scale);
                                let save_target = if !self.is_private {
                                    extract_domain(&url).map(|host| {
                                        let path = favicon_cache_path(
                                            &self.paths.favicons_dir(),
                                            &host,
                                        );
                                        (host.to_ascii_lowercase(), path)
                                    })
                                } else {
                                    None
                                };
                                let tx = self.bg_job_tx.clone();
                                let wake = Arc::clone(&self.wake_webview_ui);
                                self.disk_io.run_task(move || {
                                    let pixmap = decode_favicon_pixmap(&png_bytes, icon_px);
                                    let invalidated_host =
                                        save_target.and_then(|(host_lower, path)| {
                                            atomic_write_bytes_no_sync(&path, &png_bytes)
                                                .ok()
                                                .map(|()| host_lower)
                                        });
                                    let _ = tx.send(AsyncBgJobResult::FaviconDecoded {
                                        tab_id: Some(tab_id),
                                        expected_url: url,
                                        pixmap,
                                        invalidated_host,
                                    });
                                    wake();
                                });
                            }
                        }
                    }
                }
                WebViewEvent::WebMessage(tab_id, json) => {
                    let tab_route = self
                        .session
                        .tab(tab_id)
                        .and_then(|t| canonical_internal_url(&t.url));
                    if tab_route == Some(HOME_PAGE_URL) {
                        if let Some(msg) = home_page::parse_home_message(&json) {
                            home_messages.push((tab_id, msg));
                        }
                    } else if let Some(route) = tab_route {
                        if let Some(msg) = internal_pages::parse_internal_message(&json) {
                            if is_message_allowed_for_route(route, &msg) {
                                internal_messages.push((tab_id, route, msg));
                            }
                        }
                    }
                }
                WebViewEvent::FindMatchCount {
                    tab_id,
                    current,
                    total,
                } => {
                    if tab_id == self.session.focused_tab_id() && self.find_visible_flag.get() {
                        self.deferred_ops.push(DeferredWinOp::UpdateFindMatchCount {
                            current: current.min(total),
                            total,
                        });
                    }
                }
                WebViewEvent::ScrollCaptured(tab_id, scroll_y) => {
                    if let Some(tab) = self.session.tab_mut(tab_id) {
                        tab.scroll_y = scroll_y;
                    }
                }
                WebViewEvent::TabSleepAbortedFormDirty(tab_id) => {
                    if let Some(tab) = self.session.tab_mut(tab_id) {
                        tab.form_dirty = true;
                    }
                }
                WebViewEvent::TabSlept {
                    tab_id,
                    preview_path,
                    scroll_y,
                } => {
                    let is_visible = self.session.visible_tab_ids().contains(&tab_id);
                    if !is_visible {
                        self.loaded_home_tabs.remove(&tab_id);
                        self.last_recorded_history.remove(&tab_id);
                        if let Some(tab) = self.session.tab_mut(tab_id) {
                            tab.lifecycle = TabLifecycleState::Sleeping;
                            if let Some(y) = scroll_y {
                                tab.scroll_y = y;
                            }
                            if let Some(path) = preview_path {
                                tab.preview_path = Some(path.to_string_lossy().to_string());
                            }
                        }
                        slept_tabs.push(tab_id);
                    }
                    needs_paint = true;
                }
                WebViewEvent::ContextMenuAction { tab_id, action } => {
                    context_menu_actions.push((tab_id, action));
                }
                WebViewEvent::PasswordCaptureCandidate {
                    tab_id,
                    origin,
                    url,
                    username,
                    password,
                } => {
                    pw_capture_candidates.push((
                        tab_id,
                        origin,
                        url,
                        username,
                        password.into_string(),
                    ));
                }
                WebViewEvent::ReaderModeClosed(tab_id) => {
                    if self.reader_mode_tabs.remove(&tab_id)
                        && tab_id == self.session.focused_tab_id()
                    {
                        self.invalidate_rect(self.layout.url_box);
                    }
                }
            }
        }

        if browser_exited {
            self.handle_browser_process_exited();
            needs_paint = true;
        }
        if !slept_tabs.is_empty() {
            for &tid in &slept_tabs {
                self.reader_mode_tabs.remove(&tid);
                self.history_desynced_tabs.remove(&tid);
                self.pending_history_jump.remove(&tid);
            }
            self.clear_pending_permissions_for_tabs(&slept_tabs);
            if matches!(self.last_popover_kind, Some(PopupKind::RamMenu)) {
                let data = self.build_popover_data(None, Vec::new(), false, false);
                self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                    only_kind: Some(PopupKind::RamMenu),
                    data,
                    theme_id: self.settings.theme,
                    dpi_scale: self.dpi_scale,
                });
            }
        }
        if !dl_dom_pushes.is_empty() {
            let any_complete = dl_dom_pushes.values().any(|(pct, _, _)| *pct == Some(100));
            let should_push = self
                .last_dl_dom_push
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(300))
                || any_complete;
            if should_push {
                let dl_tabs: Vec<TabId> = self
                    .loaded_home_tabs
                    .iter()
                    .copied()
                    .filter(|&tid| {
                        self.session.tab(tid).is_some_and(|t| {
                            t.lifecycle != TabLifecycleState::Sleeping
                                && canonical_internal_url(&t.url) == Some(DOWNLOADS_PAGE_URL)
                        })
                    })
                    .collect();
                if !dl_tabs.is_empty() {
                    let mut js = String::new();
                    for (db_id, (pct, recv, total)) in dl_dom_pushes {
                        let pct_js = pct
                            .map(|p| p.to_string())
                            .unwrap_or_else(|| "null".to_string());
                        let tot_js = total
                            .map(|t| t.to_string())
                            .unwrap_or_else(|| "0".to_string());
                        let _ = std::fmt::Write::write_fmt(
                            &mut js,
                            format_args!(
                                "window.__anvilUpdateDownloadProgress&&window.__anvilUpdateDownloadProgress({db_id},{pct_js},{recv},{tot_js});"
                            ),
                        );
                    }
                    for tid in dl_tabs {
                        self.webview.execute_script(tid, &js);
                    }
                    self.last_dl_dom_push = Some(Instant::now());
                }
            }
        }
        if refresh_pw_badge {
            self.refresh_password_match_cache();
            self.refresh_bookmark_star_state();
            if self.focused_shows_bookmark_star() != !self.layout.url_bookmark_btn.is_empty() {
                self.sync_layout_and_views();
            }
        }
        if refresh_dl_popover
            || (dl_popover_dirty
                && self
                    .last_dl_popover_push
                    .is_none_or(|t| t.elapsed() >= Duration::from_millis(300)))
        {
            self.refresh_downloads_popover_if_open();
            self.last_dl_popover_push = Some(Instant::now());
        }
        for req_id in expired_permissions {
            self.handle_permission_expired(req_id);
        }
        for (req_id, tab_id, origin, permission) in incoming_permissions {
            self.enqueue_permission_request(req_id, tab_id, origin, permission);
        }
        if let Some((fs_tab_id, entering)) = pending_fs {
            if entering {
                self.html_fullscreen_tab = Some(fs_tab_id);
            } else if self.html_fullscreen_tab.is_none()
                || self.html_fullscreen_tab == Some(fs_tab_id)
            {
                self.html_fullscreen_tab = None;
            }
            self.set_fullscreen_state(self.user_fullscreen, entering);
        }
        for action in pending_actions {
            self.handle_action(action);
        }
        for url in new_tabs {
            self.open_new_tab(url);
        }
        for close_id in close_tabs {
            self.close_tab_by_id(close_id);
        }
        for (_tab_id, cm_action) in context_menu_actions {
            match cm_action {
                WebViewContextMenuAction::OpenInSplit(url) => {
                    if let Some(valid) = home_page::validate_http_url(&url) {
                        self.open_url_in_split(valid);
                    }
                }
                WebViewContextMenuAction::OpenInPrivate(url) => {
                    self.spawn_private_window_with_url(&url);
                }
                WebViewContextMenuAction::OpenInBackgroundTab(url) => {
                    if let Some(valid) = home_page::validate_http_url(&url) {
                        self.open_background_tab(valid);
                    }
                }
                WebViewContextMenuAction::CopyCleanLink(url) => {
                    let cleaned = crate::url_input::strip_tracking_params(&url);
                    if copy_text_to_clipboard_plain(self.hwnd, &cleaned) {
                        self.show_toast("Temiz bağlantı kopyalandı");
                    }
                }
                WebViewContextMenuAction::SearchSelection(text) => {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        let search_url = if let Some(tpl) = self
                            .settings
                            .custom_search_url
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| s.contains("{query}"))
                        {
                            let encoded = url::form_urlencoded::byte_serialize(trimmed.as_bytes())
                                .collect::<String>();
                            tpl.replace("{query}", &encoded)
                        } else {
                            self.settings.search_engine.search_url(trimmed)
                        };
                        self.open_new_tab(search_url);
                    }
                }
            }
        }
        for (tab_id, origin, url, username, password) in pw_capture_candidates {
            self.handle_password_capture_candidate(tab_id, origin, url, username, password);
        }
        for (tab_id, msg) in home_messages {
            match msg {
                HomeBridgeMessage::Search { query } => {
                    let target = resolve_omnibox_with_custom(
                        &query,
                        self.settings.search_engine,
                        self.settings.custom_search_url.as_deref(),
                    );
                    self.navigate_tab(tab_id, &target);
                }
                HomeBridgeMessage::Navigate { url } => {
                    if is_internal_url(&url)
                        || url == "about:blank"
                        || url.starts_with("http://")
                        || url.starts_with("https://")
                    {
                        self.navigate_tab(tab_id, &url);
                    }
                }
                HomeBridgeMessage::AddBookmark {
                    url,
                    title,
                    group_name,
                } => {
                    if !self.is_private {
                        let res = self.db.as_ref().map(|db| {
                            db.add_bookmark_in_group(&url, &title, &group_name, now_ms as i64)
                        });
                        match res {
                            Some(Ok(())) => {
                                self.reload_bookmark_bar_entries();
                                self.refresh_open_home_tabs();
                                needs_paint = true;
                            }
                            Some(Err(err)) => {
                                self.push_home_error(
                                    tab_id,
                                    &format!("Yer imi eklenemedi: {err}"),
                                );
                            }
                            None => {
                                self.push_home_error(tab_id, "Veritabanı kullanılamıyor.");
                            }
                        }
                    }
                }
                HomeBridgeMessage::RemoveBookmark { url } => {
                    if !self.is_private {
                        let res = self.db.as_ref().map(|db| db.remove_bookmark(&url));
                        match res {
                            Some(Ok(_)) => {
                                self.reload_bookmark_bar_entries();
                                self.refresh_other_home_tabs(tab_id);
                                needs_paint = true;
                            }
                            Some(Err(err)) => {
                                self.refresh_home_with_error(
                                    tab_id,
                                    &format!("Yer imi silinemedi: {err}"),
                                );
                            }
                            None => {
                                self.refresh_home_with_error(tab_id, "Veritabanı kullanılamıyor.");
                            }
                        }
                    }
                }
                HomeBridgeMessage::MoveBookmarkGroup {
                    url,
                    group_name,
                    no_reload,
                } => {
                    if !self.is_private {
                        let res = self
                            .db
                            .as_ref()
                            .map(|db| db.update_bookmark_group(&url, &group_name));
                        match res {
                            Some(Ok(_)) => {
                                self.reload_bookmark_bar_entries();
                                if no_reload {
                                    self.refresh_other_home_tabs(tab_id);
                                } else {
                                    self.refresh_open_home_tabs();
                                }
                                needs_paint = true;
                            }
                            Some(Err(err)) => {
                                self.refresh_home_with_error(
                                    tab_id,
                                    &format!("Yer imi taşınamadı: {err}"),
                                );
                            }
                            None => {
                                self.refresh_home_with_error(tab_id, "Veritabanı kullanılamıyor.");
                            }
                        }
                    }
                }
                HomeBridgeMessage::OpenNewTab { url } => {
                    self.open_new_tab(url);
                }
                HomeBridgeMessage::EditBookmark {
                    old_url,
                    url,
                    title,
                    group_name,
                } => {
                    if !self.is_private {
                        let res = self
                            .db
                            .as_ref()
                            .map(|db| db.update_bookmark(&old_url, &url, &title, &group_name));
                        match res {
                            Some(Ok(true)) => {
                                self.reload_bookmark_bar_entries();
                                self.refresh_open_home_tabs();
                                needs_paint = true;
                            }
                            Some(Ok(false)) => {
                                self.push_home_error(
                                    tab_id,
                                    "Güncellenecek yer imi bulunamadı.",
                                );
                            }
                            Some(Err(err)) => {
                                self.push_home_error(
                                    tab_id,
                                    &format!("Yer imi güncellenemedi: {err}"),
                                );
                            }
                            None => {
                                self.push_home_error(tab_id, "Veritabanı kullanılamıyor.");
                            }
                        }
                    }
                }
                HomeBridgeMessage::ReorderBookmarks { ordered_urls } => {
                    if !self.is_private {
                        let res = self
                            .db
                            .as_ref()
                            .map(|db| db.reorder_bookmarks_in_group(&ordered_urls));
                        match res {
                            Some(Ok(())) => {
                                self.reload_bookmark_bar_entries();
                                self.refresh_other_home_tabs(tab_id);
                                needs_paint = true;
                            }
                            Some(Err(err)) => {
                                self.refresh_home_with_error(
                                    tab_id,
                                    &format!("Sıralama kaydedilemedi: {err}"),
                                );
                            }
                            None => {
                                self.refresh_home_with_error(tab_id, "Veritabanı kullanılamıyor.");
                            }
                        }
                    }
                }
                HomeBridgeMessage::RenameBookmarkGroup { old_name, new_name } => {
                    if !self.is_private {
                        let res = self
                            .db
                            .as_ref()
                            .map(|db| db.rename_bookmark_group(&old_name, &new_name));
                        match res {
                            Some(Ok(_)) => {
                                self.reload_bookmark_bar_entries();
                                self.refresh_open_home_tabs();
                                needs_paint = true;
                            }
                            Some(Err(err)) => {
                                self.push_home_error(
                                    tab_id,
                                    &format!("Grup adı değiştirilemedi: {err}"),
                                );
                            }
                            None => {
                                self.push_home_error(tab_id, "Veritabanı kullanılamıyor.");
                            }
                        }
                    }
                }
                HomeBridgeMessage::DeleteBookmarkGroup { name } => {
                    if !self.is_private {
                        let res = self.db.as_ref().map(|db| db.delete_bookmark_group(&name));
                        match res {
                            Some(Ok(_)) => {
                                self.reload_bookmark_bar_entries();
                                self.refresh_open_home_tabs();
                                needs_paint = true;
                            }
                            Some(Err(err)) => {
                                self.push_home_error(
                                    tab_id,
                                    &format!("Grup silinemedi: {err}"),
                                );
                            }
                            None => {
                                self.push_home_error(tab_id, "Veritabanı kullanılamıyor.");
                            }
                        }
                    }
                }
                HomeBridgeMessage::RemoveTopSite { url } => {
                    if !self.is_private {
                        let res = self
                            .db
                            .as_ref()
                            .map(|db| db.hide_speed_dial_domain(&url, now_ms as i64));
                        match res {
                            Some(Ok(_)) => {
                                self.refresh_other_home_tabs(tab_id);
                            }
                            Some(Err(err)) => {
                                self.refresh_home_with_error(
                                    tab_id,
                                    &format!("Hızlı erişim öğesi kaldırılamadı: {err}"),
                                );
                            }
                            None => {
                                self.refresh_home_with_error(tab_id, "Veritabanı kullanılamıyor.");
                            }
                        }
                    }
                }
                HomeBridgeMessage::UnhideTopSite { url } => {
                    if !self.is_private {
                        let res = self
                            .db
                            .as_ref()
                            .map(|db| db.unhide_speed_dial_domain(&url));
                        match res {
                            Some(Ok(_)) => {
                                self.refresh_open_home_tabs();
                            }
                            Some(Err(err)) => {
                                self.push_home_error(
                                    tab_id,
                                    &format!("Hızlı erişim öğesi geri yüklenemedi: {err}"),
                                );
                            }
                            None => {
                                self.push_home_error(tab_id, "Veritabanı kullanılamıyor.");
                            }
                        }
                    }
                }
                HomeBridgeMessage::RestoreHiddenTopSites => {
                    if !self.is_private {
                        let res = self
                            .db
                            .as_ref()
                            .map(|db| db.restore_hidden_speed_dial_domains());
                        match res {
                            Some(Ok(_)) => {
                                self.refresh_open_home_tabs();
                            }
                            Some(Err(err)) => {
                                self.push_home_error(
                                    tab_id,
                                    &format!("Gizlenen öğeler geri yüklenemedi: {err}"),
                                );
                            }
                            None => {
                                self.push_home_error(tab_id, "Veritabanı kullanılamıyor.");
                            }
                        }
                    }
                }
                HomeBridgeMessage::ReorderTopSites { ordered_urls } => {
                    if !self.is_private {
                        let res = self
                            .db
                            .as_ref()
                            .map(|db| db.reorder_speed_dial_domains(&ordered_urls));
                        match res {
                            Some(Ok(())) => {
                                self.refresh_other_home_tabs(tab_id);
                            }
                            Some(Err(err)) => {
                                self.refresh_home_with_error(
                                    tab_id,
                                    &format!("Hızlı erişim sırası kaydedilemedi: {err}"),
                                );
                            }
                            None => {
                                self.refresh_home_with_error(tab_id, "Veritabanı kullanılamıyor.");
                            }
                        }
                    }
                }
                HomeBridgeMessage::OpenSettings => {
                    self.open_or_focus_internal_page(SETTINGS_PAGE_URL);
                }
                HomeBridgeMessage::RestoreUncleanSession => {
                    if !self.is_private {
                        if let Some(restored) = self.recoverable_session.take() {
                            self.webview.close_all();
                            self.loaded_home_tabs.clear();
                            self.reader_mode_tabs.clear();
                            self.tab_favicons.clear();
                            self.crashed_tab_info.clear();
                            self.tab_status_text.clear();
                            self.tab_loading_progress.clear();
                            self.pending_nav_dir.clear();
                            self.history_desynced_tabs.clear();
                            self.pending_history_jump.clear();
                            self.last_preview_capture.clear();
                            self.clear_all_pending_permissions();
                            self.session = restored;
                            self.session_dirty = true;
                            self.tab_scroll_offset = 0;
                            self.motion.tab_scroll.snap(0.0);
                            self.sync_layout_and_views();
                            self.sync_active_tab_indicator_target(false);
                            self.load_cached_favicons_for_active_workspace();
                            self.ensure_visible_tabs_mounted();
                            self.sync_url_display();
                            self.refresh_password_match_cache();
                            self.refresh_bookmark_star_state();
                            self.sync_status_pill();
                            self.show_toast("Önceki oturum geri yüklendi");
                            needs_paint = true;
                        }
                    }
                }
                HomeBridgeMessage::DismissUncleanSession => {
                    self.recoverable_session = None;
                    self.session_dirty = true;
                    self.refresh_other_home_tabs(tab_id);
                }
                HomeBridgeMessage::DismissOnboarding => {
                    if !self.is_private {
                        self.settings.onboarding_completed = true;
                        self.save_settings_if_normal();
                        self.refresh_other_home_tabs(tab_id);
                    }
                }
                HomeBridgeMessage::ImportChromeAll => {
                    self.start_chrome_all_import_background(Some(
                        crate::chrome_import::ALL_PROFILES_ID.to_string(),
                    ));
                }
                HomeBridgeMessage::SetTheme { theme_id } => {
                    self.set_theme(theme_id);
                }
                HomeBridgeMessage::OpenDefaultAppsSettings => {
                    self.deferred_ops.push(DeferredWinOp::OpenDefaultAppsSettings);
                }
            }
        }
        for (tab_id, route, msg) in internal_messages {
            self.handle_internal_page_message(tab_id, route, msg, now_ms);
        }
        if needs_paint {
            self.invalidate();
        }
    }


    pub(super) fn request_ram_sample(&self) {
        let mut roots = Vec::with_capacity(2);
        roots.push(std::process::id());
        if let Some(bp) = self.webview.browser_process_id() {
            if bp != 0 {
                roots.push(bp);
            }
        }
        self.ram_monitor.request(roots);
    }

    pub(super) fn handle_browser_process_exited(&mut self) {
        if !self.is_private {
            if let Some(ref db) = self.db {
                for track in self.download_rows.values() {
                    if track.in_progress {
                        if let Some(row_id) = track.db_row_id {
                            let _ = db.update_download_status(row_id, "interrupted");
                        }
                    }
                }
                let _ = db.mark_stale_downloads_interrupted();
            }
        }
        self.download_rows.clear();
        self.clear_all_pending_permissions();
        let visible = self.session.visible_tab_ids();
        let all_tab_ids: Vec<TabId> = self
            .session
            .workspaces()
            .iter()
            .flat_map(|w| w.tabs.iter().map(|t| t.id))
            .collect();
        for tid in all_tab_ids {
            if let Some(tab) = self.session.tab_mut(tid) {
                tab.active_download = false;
                tab.is_loading = false;
                if !visible.contains(&tid) && tab.lifecycle == TabLifecycleState::BackgroundLive {
                    tab.lifecycle = TabLifecycleState::Sleeping;
                }
            }
        }
        self.loaded_home_tabs.clear();
        self.reader_mode_tabs.clear();
        self.tab_loading_progress.clear();
        self.pending_nav_dir.clear();
        self.history_desynced_tabs.clear();
        self.pending_history_jump.clear();
        self.profile_permissions_synced = false;
        self.sync_layout_and_views();
        self.ensure_visible_tabs_mounted();
        self.refresh_open_internal_tabs(Some(DOWNLOADS_PAGE_URL));
        self.invalidate();
    }

    pub(super) fn drain_ram_updates(&mut self) {
        if let Some(breakdown) = self.ram_monitor.try_recv() {
            if breakdown != self.ram_breakdown || breakdown.total_mb != self.ram_mb {
                let total_changed = breakdown.total_mb != self.ram_mb;
                self.ram_breakdown = breakdown;
                self.ram_mb = breakdown.total_mb;
                if total_changed && !self.layout.ram_btn.is_empty() {
                    let r = self.layout.ram_btn;
                    let ram_rc = windows::Win32::Foundation::RECT {
                        left: r.x,
                        top: r.y,
                        right: r.right(),
                        bottom: r.bottom(),
                    };
                    unsafe {
                        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(
                            Some(self.hwnd),
                            Some(&ram_rc),
                            false,
                        );
                    }
                }
                if matches!(self.last_popover_kind, Some(PopupKind::RamMenu)) {
                    let data = self.build_popover_data(None, Vec::new(), false, false);
                    self.deferred_ops.push(DeferredWinOp::RefreshPopover {
                        only_kind: Some(PopupKind::RamMenu),
                        data,
                        theme_id: self.settings.theme,
                        dpi_scale: self.dpi_scale,
                    });
                }
            }
        }
    }

    pub(super) fn trigger_chrome_profile_scan_if_needed(&mut self, force: bool) {
        if self.is_private || self.chrome_profile_scanning {
            return;
        }
        if !force && self.chrome_profile_scan_done {
            return;
        }
        self.chrome_profile_scanning = true;
        if force {
            let patch = self.build_chrome_profiles_patch_json();
            self.patch_open_settings_tabs(patch);
        }
        let tx = self.bg_job_tx.clone();
        let alive = Arc::clone(&self.window_alive);
        let raw_hwnd = self.hwnd.0 as isize;
        let spawn_res = std::thread::Builder::new()
            .name("anvil-profile-scan".to_string())
            .spawn(move || {
                let profiles = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                    crate::chrome_import::detect_all_chrome_profiles,
                ))
                .unwrap_or_default();
                let _ = tx.send(AsyncBgJobResult::ChromeProfilesScanned(profiles));
                if alive.load(Ordering::Acquire) {
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(raw_hwnd as *mut _)),
                            WM_APP_WEBVIEW_WAKE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            });
        if spawn_res.is_err() {
            self.chrome_profile_scanning = false;
            self.chrome_profile_scan_done = true;
        }
    }

    pub(super) fn start_chrome_bookmarks_auto_import_background(
        &mut self,
        profile_id: Option<String>,
    ) {
        if self.is_private {
            return;
        }
        let start_msg = "Yer imleri arka planda taranıyor ve içe aktarılıyor...".to_string();
        self.internal_status_msgs
            .insert(SETTINGS_PAGE_URL, start_msg.clone());
        self.patch_open_settings_tabs(serde_json::json!({
            "status_message": start_msg,
        }));
        let tx = self.bg_job_tx.clone();
        let alive = Arc::clone(&self.window_alive);
        let raw_hwnd = self.hwnd.0 as isize;
        let spawn_res = std::thread::Builder::new()
            .name("anvil-bm-auto-import".to_string())
            .spawn(move || {
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    crate::chrome_import::import_bookmarks_from_selection(profile_id.as_deref())
                }))
                .unwrap_or_else(|_| {
                    Err("Yer imi içe aktarma sırasında beklenmeyen bir hata oluştu.".to_string())
                });
                let _ = tx.send(AsyncBgJobResult::ChromeBookmarksAutoImported(res));
                if alive.load(Ordering::Acquire) {
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(raw_hwnd as *mut _)),
                            WM_APP_WEBVIEW_WAKE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            });
        if let Err(err) = spawn_res {
            let err_msg = format!("Yer imi içe aktarma başlatılamadı: {err}");
            self.internal_status_msgs
                .insert(SETTINGS_PAGE_URL, err_msg.clone());
            self.patch_open_settings_tabs(serde_json::json!({
                "status_message": err_msg,
            }));
        }
    }

    pub(super) fn drain_bg_jobs(&mut self) {
        let mut patch_chrome_profiles = false;
        let mut patch_settings_status: Option<String> = None;
        let mut refresh_passwords = false;
        let mut refresh_home = false;
        let mut needs_paint = false;

        while let Ok(job) = self.bg_job_rx.try_recv() {
            match job {
                AsyncBgJobResult::ChromeProfilesScanned(profiles) => {
                    self.cached_chrome_profiles = profiles;
                    self.chrome_profile_scan_done = true;
                    self.chrome_profile_scanning = false;
                    patch_chrome_profiles = true;
                }
                AsyncBgJobResult::BookmarksFileParsed(res) => match res {
                    Ok(items) => {
                        let now_ms = now_epoch_ms() as i64;
                        if let Some(ref db) = self.db {
                            match db.import_bookmarks(&items, now_ms) {
                                Ok((ins, upd)) => {
                                    self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                                        title: "Yer İmleri İçe Aktarıldı".to_string(),
                                        text: format!(
                                            "{ins} yeni yer imi eklendi, {upd} güncellendi."
                                        ),
                                        is_error: false,
                                    });
                                }
                                Err(e) => {
                                    self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                                        title: "Hata".to_string(),
                                        text: format!("Veritabanı hatası: {e}"),
                                        is_error: true,
                                    });
                                }
                            }
                        }
                        self.reload_bookmark_bar_entries();
                        refresh_home = true;
                        needs_paint = true;
                    }
                    Err(err) => {
                        self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                            title: "İçe Aktarma Hatası".to_string(),
                            text: err,
                            is_error: true,
                        });
                    }
                },
                AsyncBgJobResult::ChromeBookmarksAutoImported(res) => {
                    let now_ms = now_epoch_ms() as i64;
                    match res {
                        Ok(outcome) => {
                            if !outcome.bookmarks.is_empty() {
                                if let Some(ref db) = self.db {
                                    match db.import_bookmarks(&outcome.bookmarks, now_ms) {
                                        Ok((ins, upd)) => {
                                            let msg = format!(
                                                "{} yer imleri aktarıldı: {ins} yeni, {upd} güncellendi.",
                                                outcome.source_label
                                            );
                                            self.internal_status_msgs
                                                .insert(SETTINGS_PAGE_URL, msg.clone());
                                            self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                                                title: "Yer İmi İçe Aktarma".to_string(),
                                                text: msg,
                                                is_error: false,
                                            });
                                        }
                                        Err(err) => {
                                            self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                                                title: "Yer İmi İçe Aktarma Hatası".to_string(),
                                                text: format!("Veritabanı hatası:\n{err}"),
                                                is_error: true,
                                            });
                                        }
                                    }
                                    self.reload_bookmark_bar_entries();
                                    refresh_home = true;
                                    needs_paint = true;
                                }
                            } else if outcome.found_any_file && !outcome.warnings.is_empty() {
                                self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                                    title: "Yer İmi İçe Aktarma".to_string(),
                                    text: format!(
                                        "Bulunan yer imi dosyaları okunamadı:\n{}",
                                        outcome.warnings.join("\n")
                                    ),
                                    is_error: false,
                                });
                            } else if outcome.found_any_file {
                                let list = outcome
                                    .scanned_profiles
                                    .iter()
                                    .map(|p| format!("• {p}"))
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                                    title: "Yer İmi İçe Aktarma".to_string(),
                                    text: format!(
                                        "Yer imi dosyası bulundu ancak içe aktarılabilir (http/https) yer imi kaydı yok:\n{list}\n\nTarayıcınızdan HTML olarak dışa aktarabilir veya 'HTML İçe Aktar' düğmesiyle başka bir dosya seçebilirsiniz."
                                    ),
                                    is_error: false,
                                });
                            } else {
                                let detail = if outcome.scanned_profiles.is_empty() {
                                    "Bilgisayarda otomatik desteklenen bir tarayıcı profili (Chrome, Edge, Brave, Vivaldi, Chromium, Yandex, Opera, Opera GX, Firefox) bulunamadı.".to_string()
                                } else {
                                    let list = outcome
                                        .scanned_profiles
                                        .iter()
                                        .map(|p| format!("• {p}"))
                                        .collect::<Vec<_>>()
                                        .join("\n");
                                    format!("Taranan profillerde yer imi dosyası bulunamadı:\n{list}")
                                };
                                self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                                    title: "Yer İmi İçe Aktarma".to_string(),
                                    text: format!(
                                        "{detail}\n\nTarayıcınızdan HTML olarak dışa aktarabilir veya 'HTML İçe Aktar' düğmesiyle doğrudan Bookmarks JSON / HTML dosyasını seçebilirsiniz."
                                    ),
                                    is_error: false,
                                });
                            }
                        }
                        Err(err) => {
                            self.internal_status_msgs
                                .insert(SETTINGS_PAGE_URL, err.clone());
                            self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                                title: "Yer İmi İçe Aktarma".to_string(),
                                text: err,
                                is_error: false,
                            });
                        }
                    }
                    if let Some(msg) = self.internal_status_msgs.get(SETTINGS_PAGE_URL).cloned() {
                        patch_settings_status = Some(msg);
                    }
                }
                AsyncBgJobResult::PasswordsCsvExported(res) => match res {
                    Ok((exported, skipped)) => {
                        let summary = if skipped > 0 {
                            format!(
                                "{exported} şifre dışa aktarıldı ({skipped} çözülemeyen kayıt atlandı)"
                            )
                        } else {
                            format!("{exported} şifre CSV dosyasına aktarıldı.")
                        };
                        self.internal_status_msgs
                            .insert(PASSWORDS_PAGE_URL, summary.clone());
                        self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                            title: "Dışa Aktarma Tamamlandı".to_string(),
                            text: format!(
                                "{summary}\n\nBu dosyayı güvenli bir yerde saklayın veya işiniz bitince silin."
                            ),
                            is_error: false,
                        });
                        refresh_passwords = true;
                    }
                    Err(err) => {
                        self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                            title: "Dışa Aktarma Hatası".to_string(),
                            text: err,
                            is_error: true,
                        });
                    }
                },
                AsyncBgJobResult::ScreenshotDibReady(res) => {
                    let msg = match res {
                        Ok(dib) => match write_cf_dib_to_clipboard(self.hwnd, &dib) {
                            Ok(()) => "Ekran görüntüsü panoya kopyalandı.".to_string(),
                            Err(err) => format!("Pano hatası: {err}"),
                        },
                        Err(err) => format!("Pano hatası: {err}"),
                    };
                    self.show_toast(msg);
                }
                AsyncBgJobResult::FaviconDecoded {
                    tab_id,
                    expected_url,
                    pixmap,
                    invalidated_host,
                } => {
                    if let Some(ref host_lower) = invalidated_host {
                        if tab_id.is_some() {
                            self.home_favicon_cache.borrow_mut().remove(host_lower);
                        }
                        if self.settings.show_bookmarks_bar && !self.is_private {
                            if self.domain_favicons.len() >= 128
                                && !self.domain_favicons.contains_key(host_lower)
                            {
                                self.domain_favicons.clear();
                            }
                            self.domain_favicons
                                .insert(host_lower.clone(), pixmap.clone());
                            if pixmap.is_some() && !self.layout.bookmarks_bar.is_empty() {
                                self.invalidate_rect(self.layout.bookmarks_bar);
                            }
                        } else {
                            self.domain_favicons.remove(host_lower);
                        }
                    }
                    if let (Some(tab_id), Some(pm)) = (tab_id, pixmap) {
                        let still_matches = self
                            .session
                            .tab(tab_id)
                            .is_some_and(|t| t.url == expected_url);
                        if still_matches {
                            self.tab_favicons.insert(tab_id, pm);
                            let strip = if self.layout.is_top_tabs {
                                self.layout.top_tab_strip
                            } else {
                                self.layout.left_rail
                            };
                            self.invalidate_rect(strip);
                        }
                    }
                }
                AsyncBgJobResult::SearchSuggestionsReady {
                    gen,
                    query,
                    suggestions,
                } => {
                    self.merge_remote_search_suggestions(gen, &query, suggestions);
                }
            }
        }

        if refresh_home {
            self.refresh_open_home_tabs();
        }
        if patch_chrome_profiles {
            let patch = self.build_chrome_profiles_patch_json();
            self.patch_open_settings_tabs(patch);
        }
        if let Some(status_msg) = patch_settings_status {
            self.patch_open_settings_tabs(serde_json::json!({
                "status_message": status_msg,
            }));
        }
        if refresh_passwords {
            self.refresh_open_internal_tabs(Some(PASSWORDS_PAGE_URL));
        }
        if needs_paint {
            self.invalidate();
        }
    }

    pub(super) fn drain_csv_import(&mut self) {
        let mut got = false;
        while let Ok(res) = self.csv_import_rx.try_recv() {
            got = true;
            match res {
                Ok(creds) => {
                    let now_ms = now_epoch_ms() as i64;
                    let msg = if let Some(ref db) = self.db {
                        match db.import_preencrypted_credentials(&creds, now_ms) {
                            Ok((ins, upd)) => {
                                format!("İçe aktarıldı: {ins} yeni, {upd} güncellendi")
                            }
                            Err(e) => format!("Hata: {e}"),
                        }
                    } else {
                        "Veritabanı kullanılamıyor.".to_string()
                    };
                    self.internal_status_msgs.remove(PASSWORDS_PAGE_URL);
                    self.password_import_status = Some(msg);
                    self.refresh_password_match_cache();
                }
                Err(err) => {
                    self.internal_status_msgs.remove(PASSWORDS_PAGE_URL);
                    self.password_import_status = Some(err);
                }
            }
        }
        if got {
            self.invalidate();
            self.refresh_settings_popover();
            self.refresh_open_internal_tabs(Some(PASSWORDS_PAGE_URL));
        }
    }

    pub(super) fn start_chrome_all_import_background(&mut self, profile_id: Option<String>) {
        if self.is_private {
            let msg = "Gizli pencerede içe aktarma devre dışıdır.".to_string();
            self.internal_status_msgs.insert(SETTINGS_PAGE_URL, msg.clone());
            self.internal_status_msgs.insert(PASSWORDS_PAGE_URL, msg.clone());
            self.password_import_status = Some(msg);
            self.refresh_settings_popover();
            self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            self.refresh_open_internal_tabs(Some(PASSWORDS_PAGE_URL));
            return;
        }
        if self.chrome_all_importing {
            return;
        }
        self.chrome_all_importing = true;
        let busy_msg = "Chrome verileri arka planda içe aktarılıyor...".to_string();
        self.internal_status_msgs
            .insert(SETTINGS_PAGE_URL, busy_msg.clone());
        self.internal_status_msgs
            .insert(PASSWORDS_PAGE_URL, busy_msg.clone());
        self.password_import_status = Some(busy_msg);
        self.refresh_settings_popover();
        self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
        self.refresh_open_internal_tabs(Some(PASSWORDS_PAGE_URL));

        let tx = self.chrome_all_import_tx.clone();
        let alive = Arc::clone(&self.window_alive);
        let raw_hwnd = self.hwnd.0 as isize;
        let spawn_res = std::thread::Builder::new()
            .name("anvil-chrome-import".to_string())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let mut bundle =
                        crate::chrome_import::import_from_chrome_selection(profile_id.as_deref())?;
                    let mut warnings = std::mem::take(&mut bundle.warnings);
                    let preencrypted_credentials =
                        match crate::storage::encrypt_imported_credentials(
                            &mut bundle.passwords.credentials,
                        ) {
                            Ok(enc) => enc,
                            Err(err) => {
                                warnings.push(format!("Şifre şifreleme hatası: {err}"));
                                Vec::new()
                            }
                        };
                    let v20_protected_count = bundle.passwords.v20_protected_count;
                    let failed_count = bundle.passwords.failed_count;
                    let browser_name = bundle.browser_name;
                    let profile_name = std::mem::take(&mut bundle.profile_name);
                    let settings = bundle.settings.take();
                    let bookmarks = std::mem::take(&mut bundle.bookmarks);
                    bundle.zeroize_secrets();
                    Ok(PreEncryptedChromeAllResult {
                        browser_name,
                        profile_name,
                        settings,
                        bookmarks,
                        preencrypted_credentials,
                        v20_protected_count,
                        failed_count,
                        warnings,
                    })
                }))
                .unwrap_or_else(|_| {
                    Err("Chrome içe aktarma sırasında beklenmeyen bir hata oluştu.".to_string())
                });
                let _ = tx.send(result);
                if alive.load(Ordering::Acquire) {
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(raw_hwnd as *mut _)),
                            WM_APP_CHROME_ALL_IMPORT_DONE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            });
        if let Err(err) = spawn_res {
            self.chrome_all_importing = false;
            let msg = format!("İçe aktarma iş parçacığı başlatılamadı: {err}");
            self.internal_status_msgs.insert(SETTINGS_PAGE_URL, msg.clone());
            self.internal_status_msgs.insert(PASSWORDS_PAGE_URL, msg.clone());
            self.password_import_status = Some(msg);
            self.refresh_settings_popover();
            self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            self.refresh_open_internal_tabs(Some(PASSWORDS_PAGE_URL));
        }
    }

    pub(super) fn drain_chrome_all_import(&mut self) {
        let mut got = false;
        while let Ok(res) = self.chrome_all_import_rx.try_recv() {
            got = true;
            self.chrome_all_importing = false;
            match res {
                Ok(bundle) => {
                    let now_ms = now_epoch_ms() as i64;
                    let mut settings_applied = 0usize;
                    let mut zooms_applied = 0usize;
                    let mut bm_inserted = 0usize;
                    let mut bm_updated = 0usize;
                    let mut pw_inserted = 0usize;
                    let mut pw_updated = 0usize;
                    let mut notes: Vec<String> = bundle.warnings;

                    if !self.is_private {
                        if let Some(ref imported_settings) = bundle.settings {
                            settings_applied = crate::chrome_import::apply_imported_chrome_settings(
                                &mut self.settings,
                                imported_settings,
                            );
                            self.save_settings_if_normal();
                            self.webview.set_download_dir(
                                self.settings
                                    .download_dir
                                    .as_deref()
                                    .filter(|s| !s.trim().is_empty())
                                    .map(std::path::PathBuf::from),
                            );
                            self.webview.apply_autofill_settings(
                                self.settings.password_autosave_enabled,
                                self.settings.general_autofill_enabled,
                            );
                            self.sync_webview_password_capture_script();
                            self.sync_webview_search_engine_label();
                            for (origin, perm, allow) in &imported_settings.site_permissions {
                                self.webview.set_site_permission(origin, perm, Some(*allow));
                                self.webview
                                    .set_profile_permission_state(origin, perm, *allow);
                            }
                            if let Some(ref db) = self.db {
                                let default_zoom = self.settings.default_zoom_factor();
                                for (host, zoom) in &imported_settings.site_zooms {
                                    db.set_site_zoom_with_default(host, *zoom, default_zoom);
                                    zooms_applied += 1;
                                }
                            }
                            self.sync_layout_and_views();
                        }

                        if let Some(ref db) = self.db {
                            if !bundle.bookmarks.is_empty() {
                                match db.import_bookmarks(&bundle.bookmarks, now_ms) {
                                    Ok((ins, upd)) => {
                                        bm_inserted = ins;
                                        bm_updated = upd;
                                    }
                                    Err(err) => {
                                        notes.push(format!("Yer imi veritabanı hatası: {err}"));
                                    }
                                }
                            }
                            if !bundle.preencrypted_credentials.is_empty() {
                                match db.import_preencrypted_credentials(
                                    &bundle.preencrypted_credentials,
                                    now_ms,
                                ) {
                                    Ok((ins, upd)) => {
                                        pw_inserted = ins;
                                        pw_updated = upd;
                                    }
                                    Err(err) => {
                                        notes.push(format!("Şifre veritabanı hatası: {err}"));
                                    }
                                }
                            }
                        } else {
                            notes.push("Veritabanı kullanılamıyor.".to_string());
                        }
                    } else {
                        notes.push("Gizli pencerede içe aktarma devre dışıdır.".to_string());
                    }

                    let v20_count = bundle.v20_protected_count;
                    let failed_pw = bundle.failed_count;
                    let browser_name = bundle.browser_name;
                    let profile_name = bundle.profile_name;

                    self.reload_bookmark_bar_entries();
                    self.refresh_password_match_cache();

                    let mut lines = vec![
                        format!("{browser_name} — {profile_name} profilinden aktarım tamamlandı:"),
                        if zooms_applied > 0 {
                            format!("• Ayarlar: {settings_applied} ayar, {zooms_applied} site yakınlaştırması")
                        } else {
                            format!("• Ayarlar: {settings_applied} ayar uygulandı")
                        },
                        format!("• Yer imleri: {bm_inserted} yeni, {bm_updated} güncellendi"),
                        format!("• Şifreler: {pw_inserted} yeni, {pw_updated} güncellendi"),
                    ];
                    if failed_pw > 0 && !notes.iter().any(|n| n.contains("çözülemedi")) {
                        lines.push(format!("• Çözülemeyen şifre satırı: {failed_pw}"));
                    }
                    if v20_count > 0 {
                        let already_explained = notes.iter().any(|n| n.contains("v20"));
                        if !already_explained {
                            lines.push(format!(
                                "• Not: {v20_count} şifre Chrome'un App-Bound (v20) koruması nedeniyle doğrudan okunamadı. Chrome'da chrome://password-manager/settings sayfasından CSV dışa aktarıp 'Şifre CSV'si İçe Aktar' düğmesiyle aktarabilirsiniz."
                            ));
                        }
                    }
                    for note in notes {
                        lines.push(format!("• {note}"));
                    }
                    let summary = lines.join("\n");
                    let short_summary = format!(
                        "{browser_name} — {profile_name}: {settings_applied} ayar, {bm_inserted}+{bm_updated} yer imi, {pw_inserted}+{pw_updated} şifre aktarıldı{}.",
                        if v20_count > 0 {
                            format!(" ({v20_count} şifre v20 korumalı — 'Şifre CSV'si İçe Aktar' önerilir)")
                        } else {
                            String::new()
                        }
                    );
                    self.password_import_status = None;
                    self.internal_status_msgs
                        .insert(SETTINGS_PAGE_URL, short_summary.clone());
                    self.internal_status_msgs
                        .insert(PASSWORDS_PAGE_URL, short_summary);
                    self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                        title: "Chrome İçe Aktarma".to_string(),
                        text: summary,
                        is_error: false,
                    });
                }
                Err(err) => {
                    self.password_import_status = None;
                    self.internal_status_msgs
                        .insert(SETTINGS_PAGE_URL, err.clone());
                    self.internal_status_msgs
                        .insert(PASSWORDS_PAGE_URL, err.clone());
                    self.deferred_ops.push(DeferredWinOp::ShowMessageBox {
                        title: "Chrome İçe Aktarma".to_string(),
                        text: err,
                        is_error: false,
                    });
                }
            }
        }
        if got {
            self.refresh_open_home_tabs();
            self.refresh_open_internal_tabs(Some(SETTINGS_PAGE_URL));
            self.refresh_open_internal_tabs(Some(PASSWORDS_PAGE_URL));
            self.refresh_settings_popover();
            self.invalidate();
        }
    }

    pub(super) fn on_maintenance_timer(&mut self) {
        self.drain_webview_events();
        self.drain_chrome_all_import();
        if let Some(ref mut drag) = self.tab_drag {
            if let Some(target_hwnd) = drag.merge_target_hwnd {
                let mut pt = POINT::default();
                let (sx, sy) = if unsafe { GetCursorPos(&mut pt).is_ok() } {
                    (pt.x, pt.y)
                } else {
                    (0, 0)
                };
                send_tab_drag_hover(target_hwnd, true, sx, sy);
                drag.merge_hover_last_ping = Some(Instant::now());
            }
        }
        let minimized = unsafe { IsIconic(self.hwnd).as_bool() };
        let wants_ram = !self.settings.game_flow_mode
            && !minimized
            && !self.is_fullscreen()
            && (self.settings.show_ram_pill
                || matches!(self.last_popover_kind, Some(PopupKind::RamMenu)));
        if wants_ram {
            self.request_ram_sample();
        }
        let now_ms = now_epoch_ms();
        let now_secs = now_ms / 1000;
        let mut dirty = false;
        let due = self
            .sleep
            .evaluate_due_sleeps(&self.session, &self.settings, now_ms);
        for tab_id in due {
            let preview = self.preview_path_for(tab_id);
            self.webview.prepare_and_sleep_tab(tab_id, preview, false);
            dirty = true;
        }
        if !self.is_private
            && self.session_dirty
            && self.last_session_save.elapsed() >= Duration::from_secs(SESSION_AUTOSAVE_SECS)
        {
            self.save_state_if_normal();
        }
        let backoff_active = self
            .adblock_backoff_until
            .is_some_and(|until| Instant::now() < until);
        let stale_bundled = self
            .adblock_shared
            .read()
            .ok()
            .is_some_and(|g| g.needs_refresh());
        if !self.is_private
            && self.settings.adblock_enabled
            && !self.adblock_refreshing
            && !backoff_active
            && (stale_bundled
                || AdblockService::should_auto_refresh(
                    self.settings.last_adblock_update_secs,
                    now_secs,
                ))
        {
            self.start_adblock_refresh_background();
        }
        if !minimized
            && self.active_permission_request.is_none()
            && !self.pending_permission_queue.is_empty()
            && self.last_popover_kind.is_none()
            && !self.popup_open_flag.get()
            && !self.url_edit_active
        {
            self.show_next_permission_popover();
        }
        if self
            .downloads_completed_until
            .is_some_and(|until| Instant::now() >= until)
        {
            self.downloads_completed_until = None;
            self.invalidate_rect(self.layout.downloads_btn);
        }
        if dirty {
            self.invalidate();
        }
    }

    // ------------------------------------------------------------------
    // Mouse handling
    // ------------------------------------------------------------------

    pub(super) fn find_tab_rect(&self, tab_id: TabId) -> Option<Rect> {
        self.layout
            .tab_rects
            .iter()
            .find(|(id, _, _)| *id == tab_id)
            .map(|(_, r, _)| *r)
    }

    fn clear_merge_target_hover(drag: &mut TabDragState) -> bool {
        drag.merge_hover_last_ping = None;
        if let Some(old) = drag.merge_target_hwnd.take() {
            send_tab_drag_hover(old, false, 0, 0);
            true
        } else {
            false
        }
    }

    pub(super) fn on_mouse_move(&mut self, x: i32, y: i32) {
        if self.external_tab_drag_hover {
            self.external_tab_drag_hover = false;
            self.deferred_ops
                .push(DeferredWinOp::CancelExternalDropExpiryTimer);
            self.invalidate();
        }
        if !self.tracking_mouse_leave {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            if unsafe { TrackMouseEvent(&mut tme) }.is_ok() {
                self.tracking_mouse_leave = true;
            }
        }

        if self.dragging_split {
            if let Some(ratio) = split_ratio_from_x(&self.layout, x) {
                self.session.set_split_ratio(ratio);
                self.sync_layout_and_views();
                self.invalidate();
            }
            return;
        }

        if let Some(mut bdrag) = self.bookmark_drag.take() {
            let threshold = scale_px(TAB_DRAG_THRESHOLD_LOGICAL, self.dpi_scale);
            let mut dirty_bar = false;
            if !bdrag.active && (x - bdrag.start_x).abs() >= threshold {
                bdrag.active = true;
                dirty_bar = true;
            }
            if bdrag.active {
                let hovered_folder = self.layout.bookmark_bar_items.iter().find_map(|&(idx, rect)| {
                    (rect.contains(x, y)
                        && matches!(
                            self.bookmark_bar_entries.get(idx),
                            Some(BookmarkBarSlot::Folder { .. })
                        ))
                    .then_some(idx)
                });
                if hovered_folder.is_some() {
                    if bdrag.hover_folder_idx != hovered_folder || bdrag.insert_x.is_some() {
                        bdrag.hover_folder_idx = hovered_folder;
                        bdrag.insert_x = None;
                        dirty_bar = true;
                    }
                } else {
                    if bdrag.hover_folder_idx.take().is_some() {
                        dirty_bar = true;
                    }
                    let item_chips: Vec<(usize, Rect)> = self
                        .layout
                        .bookmark_bar_items
                        .iter()
                        .copied()
                        .filter(|&(idx, _)| {
                            matches!(
                                self.bookmark_bar_entries.get(idx),
                                Some(BookmarkBarSlot::Item(_))
                            )
                        })
                        .collect();
                    if !item_chips.is_empty() {
                        let gap_half = scale_px(2, self.dpi_scale);
                        let last = item_chips[item_chips.len() - 1];
                        let mut next_target = last.0 + 1;
                        let mut next_ins_x = last.1.right() + gap_half;
                        for &(idx, rect) in &item_chips {
                            let mid = rect.x + rect.w / 2;
                            if x < mid {
                                next_target = idx;
                                next_ins_x =
                                    (rect.x - gap_half).max(self.layout.bookmarks_bar.x + 2);
                                break;
                            }
                        }
                        if next_target != bdrag.target_slot_idx
                            || bdrag.insert_x != Some(next_ins_x)
                        {
                            bdrag.target_slot_idx = next_target;
                            bdrag.insert_x = Some(next_ins_x);
                            dirty_bar = true;
                        }
                    }
                }
            }
            self.bookmark_drag = Some(bdrag);
            if dirty_bar {
                self.invalidate_rect(self.layout.bookmarks_bar);
            }
            return;
        }

        if let Some(mut drag) = self.tab_drag.take() {
            let threshold = scale_px(TAB_DRAG_THRESHOLD_LOGICAL, self.dpi_scale);
            let is_top = self.layout.is_top_tabs;
            let moved = (x - drag.start_x).abs() > threshold || (y - drag.start_y).abs() > threshold;
            let mut needs_paint = false;
            if !drag.active && moved {
                drag.active = true;
                needs_paint = true;
            }
            if drag.active {
                let drag_tab_bookmarkable = !self.is_private
                    && self
                        .session
                        .tab(drag.tab_id)
                        .is_some_and(|t| Self::is_bookmarkable_url(&t.url));
                let over_bm_bar = drag_tab_bookmarkable
                    && !self.layout.bookmarks_bar.is_empty()
                    && self.layout.bookmarks_bar.contains(x, y);
                if over_bm_bar {
                    let hovered_bm_folder =
                        self.layout.bookmark_bar_items.iter().find_map(|&(idx, rect)| {
                            (rect.contains(x, y)
                                && matches!(
                                    self.bookmark_bar_entries.get(idx),
                                    Some(BookmarkBarSlot::Folder { .. })
                                ))
                            .then_some(idx)
                        });
                    if Self::clear_merge_target_hover(&mut drag) {
                        needs_paint = true;
                    }
                    if !drag.hover_bookmarks_bar
                        || drag.hover_bookmark_folder != hovered_bm_folder
                        || drag.hover_workspace.is_some()
                        || drag.insert_before_idx.is_some()
                        || drag.detach_ready
                    {
                        drag.hover_bookmarks_bar = true;
                        drag.hover_bookmark_folder = hovered_bm_folder;
                        drag.hover_workspace = None;
                        drag.insert_before_idx = None;
                        drag.detach_ready = false;
                        needs_paint = true;
                    }
                    if let Ok(cursor) = unsafe { LoadCursorW(None, IDC_HAND) } {
                        unsafe {
                            SetCursor(Some(cursor));
                        }
                    }
                    self.tab_drag = Some(drag);
                    if needs_paint {
                        self.invalidate();
                    }
                    return;
                }
                if drag.hover_bookmarks_bar || drag.hover_bookmark_folder.is_some() {
                    drag.hover_bookmarks_bar = false;
                    drag.hover_bookmark_folder = None;
                    needs_paint = true;
                }
                let active_ws_id = self.session.active_workspace_id();
                let next_hover_ws = match hit_test(&self.layout, x, y) {
                    HitTarget::Workspace(ws_id) if ws_id != active_ws_id => Some(ws_id),
                    _ => None,
                };
                if next_hover_ws.is_some() {
                    if Self::clear_merge_target_hover(&mut drag) {
                        needs_paint = true;
                    }
                    if drag.hover_workspace != next_hover_ws
                        || drag.insert_before_idx.is_some()
                        || drag.detach_ready
                    {
                        drag.hover_workspace = next_hover_ws;
                        drag.insert_before_idx = None;
                        drag.detach_ready = false;
                        needs_paint = true;
                    }
                    if let Ok(cursor) = unsafe { LoadCursorW(None, IDC_HAND) } {
                        unsafe {
                            SetCursor(Some(cursor));
                        }
                    }
                } else {
                    if drag.hover_workspace.take().is_some() {
                        needs_paint = true;
                    }
                    let tab_has_active_dl = self
                        .session
                        .tab(drag.tab_id)
                        .is_some_and(|t| t.active_download);
                    let mut screen_pt = POINT { x, y };
                    let target_win = if !tab_has_active_dl
                        && unsafe { ClientToScreen(self.hwnd, &mut screen_pt).as_bool() }
                    {
                        find_anvil_drop_target_window(
                            self.hwnd,
                            self.is_private,
                            screen_pt.x,
                            screen_pt.y,
                        )
                    } else {
                        None
                    };
                    if let Some(target_hwnd) = target_win {
                        if drag.detach_ready || drag.insert_before_idx.is_some() {
                            drag.detach_ready = false;
                            drag.insert_before_idx = None;
                            needs_paint = true;
                        }
                        let now = Instant::now();
                        if drag.merge_target_hwnd != Some(target_hwnd) {
                            if let Some(old) = drag.merge_target_hwnd.replace(target_hwnd) {
                                send_tab_drag_hover(old, false, 0, 0);
                            }
                            send_tab_drag_hover(target_hwnd, true, screen_pt.x, screen_pt.y);
                            drag.merge_hover_last_ping = Some(now);
                            needs_paint = true;
                        } else if drag
                            .merge_hover_last_ping
                            .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_secs(1))
                        {
                            send_tab_drag_hover(target_hwnd, true, screen_pt.x, screen_pt.y);
                            drag.merge_hover_last_ping = Some(now);
                        }
                        if let Ok(cursor) = unsafe { LoadCursorW(None, IDC_HAND) } {
                            unsafe {
                                SetCursor(Some(cursor));
                            }
                        }
                        self.tab_drag = Some(drag);
                        if needs_paint {
                            self.invalidate();
                        }
                        return;
                    }
                    if Self::clear_merge_target_hover(&mut drag) {
                        needs_paint = true;
                    }
                    let can_detach = self.session.meaningful_open_tab_count() > 1
                        && !tab_has_active_dl
                        && should_detach_tab_drag(
                            x,
                            y,
                            self.client_w,
                            self.client_h,
                            self.settings.tab_bar_position,
                            self.layout.left_rail,
                            self.layout.top_bar,
                            self.dpi_scale,
                        );
                    if can_detach {
                        if !drag.detach_ready || drag.insert_before_idx.is_some() {
                            drag.detach_ready = true;
                            drag.insert_before_idx = None;
                            needs_paint = true;
                        }
                        if let Ok(cursor) = unsafe { LoadCursorW(None, IDC_SIZEALL) } {
                            unsafe {
                                SetCursor(Some(cursor));
                            }
                        }
                        self.tab_drag = Some(drag);
                        if needs_paint {
                            self.invalidate();
                        }
                        return;
                    }
                    if drag.detach_ready {
                        drag.detach_ready = false;
                        needs_paint = true;
                        if let Ok(cursor) = unsafe { LoadCursorW(None, IDC_HAND) } {
                            unsafe {
                                SetCursor(Some(cursor));
                            }
                        }
                    }
                    // Auto-scroll overflowing tab strip when dragging near start/end edge of `tab_list_clip`.
                    if self.layout.max_tab_scroll > 0 && !self.layout.tab_list_clip.is_empty() {
                        let clip = self.layout.tab_list_clip;
                        let step = scale_px(18, self.dpi_scale).max(8);
                        let scroll_delta = if is_top {
                            let edge = scale_px(24, self.dpi_scale).min(clip.w / 4).max(8);
                            if x < clip.x + edge {
                                -step
                            } else if x > clip.right() - edge {
                                step
                            } else {
                                0
                            }
                        } else {
                            let edge = scale_px(24, self.dpi_scale).min(clip.h / 4).max(8);
                            if y < clip.y + edge {
                                -step
                            } else if y > clip.bottom() - edge {
                                step
                            } else {
                                0
                            }
                        };
                        if scroll_delta != 0 {
                            let next_scroll = (self.tab_scroll_offset + scroll_delta)
                                .clamp(0, self.layout.max_tab_scroll);
                            if next_scroll != self.tab_scroll_offset {
                                self.tab_scroll_offset = next_scroll;
                                self.motion.tab_scroll.snap(next_scroll as f32);
                                self.sync_layout_and_views();
                                self.sync_active_tab_indicator_target(false);
                                needs_paint = true;
                            }
                        }
                    }

                    let mut next_insert_slot: Option<usize> = None;
                    if let Some(from_idx) = self
                        .session
                        .active_workspace()
                        .tabs
                        .iter()
                        .position(|t| t.id == drag.tab_id)
                    {
                        if let Some((target_id, target_r, _)) = self
                            .layout
                            .tab_rects
                            .iter()
                            .find(|(_, r, _)| {
                                !r.is_empty()
                                    && if is_top {
                                        x >= r.x && x < r.right()
                                    } else {
                                        y >= r.y && y < r.bottom()
                                    }
                            })
                            .copied()
                        {
                            if let Some(to_idx) = self
                                .session
                                .active_workspace()
                                .tabs
                                .iter()
                                .position(|t| t.id == target_id)
                            {
                                if from_idx != to_idx && self.session.reorder_tab(from_idx, to_idx)
                                {
                                    self.session_dirty = true;
                                    self.sync_layout_and_views();
                                    self.sync_active_tab_indicator_target(false);
                                    needs_paint = true;
                                }
                                let tabs = &self.session.active_workspace().tabs;
                                let pinned_count = tabs.iter().filter(|t| t.pinned).count();
                                let drag_pinned = tabs
                                    .iter()
                                    .find(|t| t.id == drag.tab_id)
                                    .is_some_and(|t| t.pinned);
                                let after_half = if is_top {
                                    x >= target_r.x + target_r.w / 2
                                } else {
                                    y >= target_r.y + target_r.h / 2
                                };
                                let raw_slot = if after_half { to_idx + 1 } else { to_idx };
                                let clamped_slot = if drag_pinned {
                                    raw_slot.min(pinned_count)
                                } else {
                                    raw_slot.clamp(pinned_count, tabs.len())
                                };
                                next_insert_slot = Some(clamped_slot);
                            }
                        } else if let Some((group_id, group_r)) = self
                            .layout
                            .tab_group_rects
                            .iter()
                            .find(|(_, r)| {
                                !r.is_empty()
                                    && if is_top {
                                        x >= r.x && x < r.right()
                                    } else {
                                        y >= r.y && y < r.bottom()
                                    }
                            })
                            .copied()
                        {
                            let tabs = &self.session.active_workspace().tabs;
                            let pinned_count = tabs.iter().filter(|t| t.pinned).count();
                            let drag_pinned = tabs
                                .iter()
                                .find(|t| t.id == drag.tab_id)
                                .is_some_and(|t| t.pinned);
                            let first_member = tabs
                                .iter()
                                .position(|t| t.group_id == Some(group_id) && !t.pinned);
                            let last_member = tabs
                                .iter()
                                .rposition(|t| t.group_id == Some(group_id) && !t.pinned);
                            if let (Some(first_idx), Some(last_idx)) = (first_member, last_member) {
                                let after_half = if is_top {
                                    x >= group_r.x + group_r.w / 2
                                } else {
                                    y >= group_r.y + group_r.h / 2
                                };
                                let raw_slot = if after_half { last_idx + 1 } else { first_idx };
                                let clamped_slot = if drag_pinned {
                                    raw_slot.min(pinned_count)
                                } else {
                                    raw_slot.clamp(pinned_count, tabs.len())
                                };
                                next_insert_slot = Some(clamped_slot);
                            }
                        } else if !self.layout.tab_list_clip.is_empty()
                            && self.layout.tab_list_clip.contains(x, y)
                        {
                            let tabs = &self.session.active_workspace().tabs;
                            let pinned_count = tabs.iter().filter(|t| t.pinned).count();
                            let drag_pinned = tabs
                                .iter()
                                .find(|t| t.id == drag.tab_id)
                                .is_some_and(|t| t.pinned);
                            next_insert_slot = Some(if drag_pinned {
                                pinned_count
                            } else {
                                tabs.len()
                            });
                        }
                    }
                    if drag.insert_before_idx != next_insert_slot {
                        drag.insert_before_idx = next_insert_slot;
                        needs_paint = true;
                    }
                }
            }
            self.tab_drag = Some(drag);
            if needs_paint {
                self.invalidate();
            }
            return;
        }

        // Vertical Sidebar Hover-to-Expand (UX #7).
        if self.settings.tab_bar_position == crate::config::TabBarPosition::Left
            && !self.settings.sidebar_expanded
            && self.settings.sidebar_hover_expand
            && !self.is_fullscreen()
        {
            if !self.layout.left_rail.is_empty() && self.layout.left_rail.contains(x, y) {
                if self.sidebar_hover_pending_collapse {
                    self.sidebar_hover_pending_collapse = false;
                    self.deferred_ops
                        .push(DeferredWinOp::CancelSidebarHoverCollapseTimer);
                }
                if !self.sidebar_hover_open && !self.sidebar_hover_pending_expand {
                    self.sidebar_hover_pending_expand = true;
                    self.deferred_ops
                        .push(DeferredWinOp::ArmSidebarHoverExpandTimer);
                }
            } else {
                if self.sidebar_hover_pending_expand {
                    self.sidebar_hover_pending_expand = false;
                    self.deferred_ops
                        .push(DeferredWinOp::CancelSidebarHoverExpandTimer);
                }
                if self.sidebar_hover_open
                    && !self.sidebar_hover_pending_collapse
                    && !self.has_sidebar_anchored_context_menu()
                {
                    self.sidebar_hover_pending_collapse = true;
                    self.deferred_ops
                        .push(DeferredWinOp::ArmSidebarHoverCollapseTimer);
                }
            }
        }

        let target = hit_test(&self.layout, x, y);
        if target != self.hovered_target {
            let prev_target = self.hovered_target;
            self.hovered_target = target;
            if target != HitTarget::None && target != HitTarget::DragArea {
                if !self.settings.game_flow_mode
                    && self.settings.animation_speed != AnimationSpeed::Off
                {
                    self.motion.hover_alpha.snap(0.15);
                    self.motion
                        .hover_alpha
                        .set_target(1.0, ChromeMotionState::HOVER_DURATION_SECS);
                    self.ensure_anim_timer();
                }
            } else {
                self.motion.hover_alpha.snap(1.0);
            }
            self.invalidate_for_hit_target(prev_target);
            self.invalidate_for_hit_target(target);
        }

        let next_hover_tab = match target {
            HitTarget::Tab(id) | HitTarget::TabClose(id) | HitTarget::TabMute(id) => Some(id),
            _ => None,
        };
        if next_hover_tab != self.hovered_preview_tab {
            self.hovered_preview_tab = next_hover_tab;
            if !matches!(target, HitTarget::TabMute(_)) {
                let rect = next_hover_tab.and_then(|id| self.find_tab_rect(id));
                self.on_tab_hover_changed(next_hover_tab, rect);
            }
        }

        let next_tip_target = match target {
            HitTarget::SidebarToggle
            | HitTarget::Back
            | HitTarget::Forward
            | HitTarget::Reload
            | HitTarget::Home
            | HitTarget::UrlSecurity
            | HitTarget::UrlReader
            | HitTarget::UrlBookmark
            | HitTarget::Shield
            | HitTarget::ZoomPill
            | HitTarget::Passwords
            | HitTarget::Downloads
            | HitTarget::MediaHub
            | HitTarget::GameMode
            | HitTarget::SplitToggle
            | HitTarget::RamPill
            | HitTarget::Menu
            | HitTarget::NewTab
            | HitTarget::TabMute(_)
            | HitTarget::TabGroupHeader(_)
            | HitTarget::SplitSwap
            | HitTarget::SplitCloseLeft
            | HitTarget::SplitCloseRight
            | HitTarget::Workspace(_)
            | HitTarget::Settings
            | HitTarget::BookmarkBarItem(_)
            | HitTarget::BookmarkBarOverflow => target,
            _ => HitTarget::None,
        };
        if next_tip_target != self.hovered_tooltip_target {
            let prev_tip = self.hovered_tooltip_target;
            self.hovered_tooltip_target = next_tip_target;
            if next_hover_tab.is_none() || matches!(next_tip_target, HitTarget::TabMute(_)) {
                self.on_tooltip_hover_changed(next_tip_target);
            } else if matches!(prev_tip, HitTarget::TabMute(_)) {
                let rect = next_hover_tab.and_then(|id| self.find_tab_rect(id));
                self.on_tab_hover_changed(next_hover_tab, rect);
            }
        }
    }

    pub(super) fn on_mouse_leave(&mut self) {
        self.tracking_mouse_leave = false;
        if self.sidebar_hover_pending_expand {
            self.sidebar_hover_pending_expand = false;
            self.deferred_ops
                .push(DeferredWinOp::CancelSidebarHoverExpandTimer);
        }
        if self.sidebar_hover_open
            && !self.sidebar_hover_pending_collapse
            && self.tab_drag.is_none()
            && !self.has_sidebar_anchored_context_menu()
        {
            self.sidebar_hover_pending_collapse = true;
            self.deferred_ops
                .push(DeferredWinOp::ArmSidebarHoverCollapseTimer);
        }
        let prev_target = self.hovered_target;
        if prev_target != HitTarget::None {
            self.hovered_target = HitTarget::None;
            self.motion.hover_alpha.snap(1.0);
        }
        if self.hovered_preview_tab.take().is_some() {
            self.on_tab_hover_changed(None, None);
        }
        if self.hovered_tooltip_target != HitTarget::None {
            self.hovered_tooltip_target = HitTarget::None;
            self.on_tooltip_hover_changed(HitTarget::None);
        }
        if prev_target != HitTarget::None {
            self.invalidate_for_hit_target(prev_target);
        }
    }

    pub(super) fn on_left_button_down(&mut self, x: i32, y: i32) {
        if !self.popup_open_flag.get() {
            self.set_last_popover_kind(None);
            self.confirm_clear_passwords_until = None;
        }
        let target = hit_test(&self.layout, x, y);
        self.pending_hover = None;
        self.hovered_preview_tab = None;
        self.hovered_tooltip_target = HitTarget::None;
        self.deferred_ops.push(DeferredWinOp::CancelHoverTimerAndHide);
        if self.url_edit_active && !matches!(target, HitTarget::UrlBox | HitTarget::NewTab) {
            self.cancel_url_edit(matches!(target, HitTarget::DragArea | HitTarget::None));
        }
        match target {
            HitTarget::SidebarToggle => self.toggle_sidebar(),
            HitTarget::Back => {
                let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                if ctrl {
                    self.open_history_target_in_new_tab(-1);
                } else {
                    self.go_back();
                }
            }
            HitTarget::Forward => {
                let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                if ctrl {
                    self.open_history_target_in_new_tab(1);
                } else {
                    self.go_forward();
                }
            }
            HitTarget::Reload => {
                let focused = self.session.focused_tab_id();
                let is_loading = self.session.tab(focused).is_some_and(|t| t.is_loading);
                if is_loading {
                    self.webview.stop(focused);
                } else {
                    self.reload_focused_tab();
                }
            }
            HitTarget::Home => {
                let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                let target_url = self.settings.resolved_homepage_url();
                if ctrl {
                    self.open_new_tab(target_url);
                } else {
                    let focused = self.session.focused_tab_id();
                    self.navigate_tab(focused, &target_url);
                }
            }
            HitTarget::UrlSecurity => self.on_url_security_clicked(self.layout.url_security_btn),
            HitTarget::UrlReader => self.toggle_reader_mode(),
            HitTarget::UrlBookmark => self.on_bookmark_star_clicked(self.layout.url_bookmark_btn),
            HitTarget::UrlBox => self.focus_url_bar(),
            HitTarget::Shield => self.on_shield_clicked(self.layout.shield_btn),
            HitTarget::ZoomPill => self.on_zoom_pill_clicked(self.layout.zoom_btn),
            HitTarget::Passwords => self.on_passwords_clicked(self.layout.passwords_btn),
            HitTarget::Downloads => self.on_downloads_clicked(self.layout.downloads_btn),
            HitTarget::MediaHub => self.on_media_hub_clicked(self.layout.media_hub_btn),
            HitTarget::GameMode => self.toggle_game_flow_mode(),
            HitTarget::SplitToggle => self.toggle_split_view(),
            HitTarget::RamPill => self.on_ram_pill_clicked(self.layout.ram_btn),
            HitTarget::Menu => self.on_menu_clicked(self.layout.menu_btn),
            HitTarget::WinMin => {
                self.deferred_ops.push(DeferredWinOp::ShowWindow(SW_MINIMIZE));
            }
            HitTarget::WinMax => {
                let cmd = if unsafe { IsZoomed(self.hwnd).as_bool() } {
                    SW_RESTORE
                } else {
                    SW_MAXIMIZE
                };
                self.deferred_ops.push(DeferredWinOp::ShowWindow(cmd));
            }
            HitTarget::WinClose => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            HitTarget::Tab(tab_id) => {
                self.activate_tab_by_id(tab_id);
                self.tab_drag = Some(TabDragState {
                    tab_id,
                    start_x: x,
                    start_y: y,
                    active: false,
                    hover_workspace: None,
                    insert_before_idx: None,
                    hover_bookmarks_bar: false,
                    hover_bookmark_folder: None,
                    detach_ready: false,
                    merge_target_hwnd: None,
                    merge_hover_last_ping: None,
                });
                unsafe {
                    SetCapture(self.hwnd);
                }
            }
            HitTarget::TabMute(tab_id) => self.toggle_mute_tab(tab_id),
            HitTarget::TabClose(tab_id) => self.close_tab_by_id_ex(tab_id, false, false),
            HitTarget::TabGroupHeader(group_id) => {
                if self.session.toggle_group_collapsed(group_id).is_some() {
                    self.session_dirty = true;
                    self.sync_layout_and_views();
                    self.sync_active_tab_indicator_target(false);
                    self.invalidate();
                }
            }
            HitTarget::NewTab => {
                let url = self.settings.resolved_new_tab_url();
                let focus = url == HOME_PAGE_URL || url == "about:blank";
                self.open_new_tab_ex(url, !focus);
                if focus {
                    self.focus_url_bar_with_options(true, Some(String::new()));
                } else if self.url_edit_active {
                    self.cancel_url_edit(true);
                }
            }
            HitTarget::Workspace(ws_id) => self.switch_workspace_by_id(ws_id),
            HitTarget::Settings => self.on_settings_clicked(self.layout.settings_btn),
            HitTarget::SplitDivider => {
                self.dragging_split = true;
                unsafe {
                    SetCapture(self.hwnd);
                }
            }
            HitTarget::SplitHeaderLeft | HitTarget::SplitHeaderRight => {
                let pane = if target == HitTarget::SplitHeaderLeft {
                    SplitPane::Left
                } else {
                    SplitPane::Right
                };
                if self
                    .session
                    .active_workspace()
                    .split
                    .is_some_and(|s| s.focused != pane)
                {
                    let prev_focused = self.session.focused_tab_id();
                    self.clear_find_highlights_if_open(prev_focused);
                    self.session.focus_split_pane(pane);
                    self.reset_find_match_count_if_visible();
                    self.sync_url_display();
                    self.refresh_password_match_cache();
                    self.refresh_bookmark_star_state();
                    self.sync_layout_and_views();
                    self.sync_active_tab_indicator_target(true);
                    self.sync_status_pill();
                    self.focus_active_webview_if_unobscured();
                    self.invalidate();
                } else {
                    self.focus_active_webview_if_unobscured();
                }
            }
            HitTarget::SplitCloseLeft | HitTarget::SplitCloseRight => {
                let pane = if target == HitTarget::SplitCloseLeft {
                    SplitPane::Left
                } else {
                    SplitPane::Right
                };
                let prev_focused = self.session.focused_tab_id();
                let old_visible = self.session.visible_tab_ids();
                if self.session.close_split_pane(pane, now_epoch_ms()) {
                    self.clear_find_highlights_if_open(prev_focused);
                    self.session_dirty = true;
                    let new_visible = self.session.visible_tab_ids();
                    for prev_id in old_visible {
                        if !new_visible.contains(&prev_id) {
                            self.webview.set_tab_visible(prev_id, false, true);
                        }
                    }
                    self.reset_find_match_count_if_visible();
                    self.sync_layout_and_views();
                    self.sync_url_display();
                    self.refresh_password_match_cache();
                    self.refresh_bookmark_star_state();
                    self.sync_status_pill();
                    self.invalidate();
                }
            }
            HitTarget::SplitSwap => {
                if self.session.swap_split_panes() {
                    self.session_dirty = true;
                    self.reset_find_match_count_if_visible();
                    self.sync_layout_and_views();
                    self.sync_url_display();
                    self.refresh_password_match_cache();
                    self.refresh_bookmark_star_state();
                    self.sync_status_pill();
                    self.invalidate();
                }
            }
            HitTarget::BookmarkBarItem(idx) => {
                match self.bookmark_bar_entries.get(idx).cloned() {
                    Some(BookmarkBarSlot::Folder { group_name, items }) => {
                        let anchor = self
                            .layout
                            .bookmark_bar_items
                            .iter()
                            .find(|&&(i, _)| i == idx)
                            .map(|&(_, r)| r)
                            .unwrap_or(self.layout.bookmarks_bar);
                        self.open_bookmark_folder_popover(group_name, items, anchor);
                    }
                    Some(BookmarkBarSlot::Item(_)) => {
                        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                        self.bookmark_drag = Some(BookmarkDragState {
                            slot_idx: idx,
                            start_x: x,
                            ctrl_held: ctrl,
                            active: false,
                            target_slot_idx: idx,
                            insert_x: None,
                            hover_folder_idx: None,
                        });
                        unsafe {
                            SetCapture(self.hwnd);
                        }
                    }
                    None => {}
                }
            }
            HitTarget::BookmarkBarOverflow => {
                let start_idx = self
                    .layout
                    .bookmark_bar_overflow_idx
                    .unwrap_or(self.layout.bookmark_bar_items.len());
                let mut overflow_items = Vec::new();
                for slot in self.bookmark_bar_entries.iter().skip(start_idx) {
                    match slot {
                        BookmarkBarSlot::Item(bm) => overflow_items.push(bm.clone()),
                        BookmarkBarSlot::Folder { items, .. } => {
                            overflow_items.extend(items.iter().cloned());
                        }
                    }
                }
                self.open_bookmark_folder_popover(
                    "Diğer Yer İmleri".to_string(),
                    overflow_items,
                    self.layout.bookmarks_bar_overflow,
                );
            }
            HitTarget::DragArea | HitTarget::None => {
                if self.url_edit_active {
                    self.cancel_url_edit(true);
                }
                self.dismiss_popups();
            }
        }
    }

    pub(super) fn open_history_target_in_new_tab(&mut self, dir: i8) {
        let focused = self.session.focused_tab_id();
        let url = self.session.tab(focused).and_then(|t| {
            if dir < 0 && t.history.can_go_back() {
                t.history.entries.get(t.history.index - 1).cloned()
            } else if dir > 0 && t.history.can_go_forward() {
                t.history.entries.get(t.history.index + 1).cloned()
            } else {
                None
            }
        });
        if let Some(u) = url {
            self.open_new_tab(u);
        }
    }

    pub(super) fn on_left_button_up(&mut self, pt_x: i32, pt_y: i32, canceled: bool) {
        let was_dragging_split = self.dragging_split;
        let tdrag_opt = self.tab_drag.take();
        let bdrag_opt = self.bookmark_drag.take();
        let had_capture = was_dragging_split || tdrag_opt.is_some() || bdrag_opt.is_some();
        self.dragging_split = false;
        if was_dragging_split && !canceled {
            self.session_dirty = true;
        }
        if had_capture && unsafe { GetCapture() } == self.hwnd {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        if let Some(mut drag) = tdrag_opt {
            let merge_target = drag.merge_target_hwnd.take();
            if let Some(target_hwnd) = merge_target {
                send_tab_drag_hover(target_hwnd, false, 0, 0);
            }
            if !canceled && drag.active {
                if let Some(target_hwnd) = merge_target {
                    let mut pt = POINT { x: pt_x, y: pt_y };
                    let drop_pos = if unsafe { ClientToScreen(self.hwnd, &mut pt).as_bool() } {
                        Some((pt.x, pt.y))
                    } else {
                        None
                    };
                    self.merge_tab_to_window(drag.tab_id, target_hwnd, drop_pos);
                } else if drag.detach_ready {
                    let mut pt = POINT { x: pt_x, y: pt_y };
                    let drop_pos = if unsafe { ClientToScreen(self.hwnd, &mut pt).as_bool() } {
                        Some((
                            pt.x.saturating_sub(scale_px(140, self.dpi_scale)),
                            pt.y.saturating_sub(scale_px(24, self.dpi_scale)),
                        ))
                    } else {
                        None
                    };
                    self.detach_tab_to_new_window(drag.tab_id, drop_pos);
                } else if drag.hover_bookmarks_bar && !self.is_private {
                    let target_group = drag
                        .hover_bookmark_folder
                        .and_then(|idx| match self.bookmark_bar_entries.get(idx) {
                            Some(BookmarkBarSlot::Folder { group_name, .. }) => {
                                Some(group_name.clone())
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| crate::storage::DEFAULT_BOOKMARK_GROUP.to_string());
                    if let Some((tab_url, tab_title)) = self
                        .session
                        .tab(drag.tab_id)
                        .filter(|t| Self::is_bookmarkable_url(&t.url))
                        .map(|t| (t.url.clone(), t.title.clone()))
                    {
                        if let Some(ref db) = self.db {
                            let now_ms = now_epoch_ms() as i64;
                            let _ = db.add_bookmark_in_group(
                                &tab_url,
                                &tab_title,
                                &target_group,
                                now_ms,
                            );
                        }
                        self.reload_bookmark_bar_entries();
                        self.refresh_bookmark_star_state();
                        self.refresh_open_home_tabs();
                        self.sync_layout_and_views();
                        let display_title = if tab_title.trim().is_empty() {
                            tab_url.as_str()
                        } else {
                            tab_title.trim()
                        };
                        self.show_toast(format!(
                            "'{display_title}' -> '{target_group}' yer imlerine eklendi"
                        ));
                    }
                } else if let Some(target_ws) = drag.hover_workspace {
                    let ws_name = self
                        .session
                        .workspaces()
                        .iter()
                        .find(|w| w.id == target_ws)
                        .map(|w| w.name.clone())
                        .unwrap_or_default();
                    let now_ms = now_epoch_ms();
                    let was_visible = self.session.visible_tab_ids().contains(&drag.tab_id);
                    if self.session.move_tab_to_workspace(drag.tab_id, target_ws, now_ms) {
                        self.session_dirty = true;
                        self.sleep.schedule_workspace_grace(
                            [drag.tab_id],
                            now_ms,
                            self.settings.workspace_grace_seconds,
                        );
                        if was_visible {
                            self.webview.set_tab_visible(drag.tab_id, false, true);
                        }
                        self.exit_html_fullscreen_if_tab_hidden();
                        self.sync_layout_and_views();
                        self.ensure_visible_tabs_mounted();
                        self.sync_url_display();
                        self.refresh_password_match_cache();
                        self.refresh_bookmark_star_state();
                        self.sync_status_pill();
                        if !ws_name.is_empty() {
                            self.show_toast(format!("Sekme '{ws_name}' alanına taşındı"));
                        }
                    }
                }
            }
            if drag.active {
                self.invalidate();
            }
            self.maybe_arm_sidebar_hover_collapse_from_cursor();
        }
        if let Some(bdrag) = bdrag_opt {
            if canceled {
                if bdrag.active {
                    self.invalidate_rect(self.layout.bookmarks_bar);
                }
            } else if bdrag.active {
                if let Some(folder_idx) = bdrag.hover_folder_idx {
                    if !self.is_private {
                        let dragged_bm = match self.bookmark_bar_entries.get(bdrag.slot_idx) {
                            Some(BookmarkBarSlot::Item(bm)) => Some(bm.clone()),
                            _ => None,
                        };
                        let target_folder = match self.bookmark_bar_entries.get(folder_idx) {
                            Some(BookmarkBarSlot::Folder { group_name, .. }) => {
                                Some(group_name.clone())
                            }
                            _ => None,
                        };
                        if let (Some(bm), Some(folder_name)) = (dragged_bm, target_folder) {
                            if let Some(ref db) = self.db {
                                let _ = db.update_bookmark_group(&bm.url, &folder_name);
                            }
                            self.reload_bookmark_bar_entries();
                            self.refresh_open_home_tabs();
                            self.sync_layout_and_views();
                            let title = if bm.title.trim().is_empty() {
                                bm.url.as_str()
                            } else {
                                bm.title.trim()
                            };
                            self.show_toast(format!(
                                "'{title}' -> '{folder_name}' klasörüne taşındı"
                            ));
                        }
                    }
                } else if let Some(ordered_urls) = compute_bookmark_reorder_urls(
                    &self.bookmark_bar_entries,
                    bdrag.slot_idx,
                    bdrag.target_slot_idx,
                ) {
                    if !self.is_private {
                        if let Some(ref db) = self.db {
                            let _ = db.reorder_bookmarks_in_group(&ordered_urls);
                        }
                        self.reload_bookmark_bar_entries();
                        self.refresh_open_home_tabs();
                    }
                }
                self.invalidate_rect(self.layout.bookmarks_bar);
            } else if let Some(BookmarkBarSlot::Item(bm)) =
                self.bookmark_bar_entries.get(bdrag.slot_idx)
            {
                if let Some(url) = home_page::validate_http_url(&bm.url) {
                    if bdrag.ctrl_held {
                        self.open_new_tab(url);
                    } else {
                        let focused = self.session.focused_tab_id();
                        self.navigate_tab(focused, &url);
                    }
                }
            }
        }
    }

    pub(super) fn on_middle_button_down(&mut self, x: i32, y: i32) {
        match hit_test(&self.layout, x, y) {
            HitTarget::Tab(tab_id) | HitTarget::TabClose(tab_id) | HitTarget::TabMute(tab_id) => {
                self.pending_hover = None;
                self.hovered_preview_tab = None;
                self.deferred_ops
                    .push(DeferredWinOp::CancelHoverTimerAndHide);
                self.close_tab_by_id(tab_id);
            }
            HitTarget::Back => self.open_history_target_in_new_tab(-1),
            HitTarget::Forward => self.open_history_target_in_new_tab(1),
            HitTarget::Reload => {
                let focused = self.session.focused_tab_id();
                self.handle_popup_action(PopupAction::DuplicateTab(focused));
            }
            HitTarget::Home => self.open_new_tab(self.settings.resolved_homepage_url()),
            HitTarget::ZoomPill => self.adjust_zoom(None),
            HitTarget::BookmarkBarItem(idx) => {
                match self.bookmark_bar_entries.get(idx).cloned() {
                    Some(BookmarkBarSlot::Item(bm)) => {
                        if let Some(url) = home_page::validate_http_url(&bm.url) {
                            self.open_new_tab(url);
                        }
                    }
                    Some(BookmarkBarSlot::Folder { items, .. }) => {
                        for bm in items.into_iter().take(15) {
                            if let Some(url) = home_page::validate_http_url(&bm.url) {
                                self.open_new_tab(url);
                            }
                        }
                    }
                    None => {}
                }
            }
            _ => {}
        }
    }

    pub(super) fn on_right_button_up(&mut self, x: i32, y: i32) {
        match hit_test(&self.layout, x, y) {
            HitTarget::Tab(tab_id) | HitTarget::TabClose(tab_id) | HitTarget::TabMute(tab_id) => {
                self.on_tab_context_menu(tab_id, x, y);
            }
            HitTarget::TabGroupHeader(group_id) => {
                let anchor = self
                    .layout
                    .tab_group_rects
                    .iter()
                    .find(|&&(id, _)| id == group_id)
                    .map(|&(_, r)| r)
                    .unwrap_or_else(|| Rect::new(x, y, 1, 1));
                self.on_tab_group_context_menu(group_id, anchor);
            }
            HitTarget::Back | HitTarget::Forward => {
                let forward = hit_test(&self.layout, x, y) == HitTarget::Forward;
                let anchor = if forward {
                    self.layout.forward_btn
                } else {
                    self.layout.back_btn
                };
                self.on_nav_history_menu(forward, anchor);
            }
            HitTarget::Workspace(ws_id) => {
                let anchor = self
                    .layout
                    .workspace_rects
                    .iter()
                    .find(|(id, _)| *id == ws_id)
                    .map(|(_, r)| *r)
                    .unwrap_or_else(|| Rect::new(x, y, 1, 1));
                self.on_workspace_context_menu(ws_id, anchor);
            }
            HitTarget::BookmarkBarItem(idx) => {
                match self.bookmark_bar_entries.get(idx).cloned() {
                    Some(BookmarkBarSlot::Item(bm)) => {
                        self.open_bookmark_context_menu(bm, x, y);
                    }
                    Some(BookmarkBarSlot::Folder { group_name, items }) => {
                        let anchor = self
                            .layout
                            .bookmark_bar_items
                            .iter()
                            .find(|&&(i, _)| i == idx)
                            .map(|&(_, r)| r)
                            .unwrap_or(self.layout.bookmarks_bar);
                        self.open_bookmark_folder_popover(group_name, items, anchor);
                    }
                    None => {}
                }
            }
            _ => {}
        }
    }

    pub(super) fn on_mouse_wheel(&mut self, screen_x: i32, screen_y: i32, delta: i32) {
        let mut pt = POINT {
            x: screen_x,
            y: screen_y,
        };
        if !unsafe { ScreenToClient(self.hwnd, &mut pt) }.as_bool() {
            return;
        }
        let in_strip = if self.layout.is_top_tabs {
            self.layout.top_tab_strip.contains(pt.x, pt.y)
        } else {
            self.layout.left_rail.contains(pt.x, pt.y)
        };
        if !in_strip || self.layout.max_tab_scroll <= 0 {
            return;
        }
        let step = if self.layout.is_top_tabs {
            scale_px(88, self.dpi_scale).max(1) as i64
        } else {
            scale_px(TAB_ROW_HEIGHT_LOGICAL, self.dpi_scale).max(1) as i64
        };
        self.tab_wheel_accum = self.tab_wheel_accum.saturating_add(delta);
        let scroll_delta = -((self.tab_wheel_accum as i64 * step) / 120) as i32;
        if scroll_delta == 0 {
            return;
        }
        let consumed = ((scroll_delta as i64 * 120) / step) as i32;
        self.tab_wheel_accum = self.tab_wheel_accum.saturating_add(consumed);
        let base = if self.motion.tab_scroll.is_active() {
            self.motion.tab_scroll.target().round() as i32
        } else {
            self.tab_scroll_offset
        };
        let next = (base.saturating_add(scroll_delta)).clamp(0, self.layout.max_tab_scroll);
        if next != base || (!self.motion.tab_scroll.is_active() && next != self.tab_scroll_offset)
        {
            if !self.motion.tab_scroll.is_active() {
                self.motion.tab_scroll.snap(self.tab_scroll_offset as f32);
            }
            self.motion
                .tab_scroll
                .set_target(next as f32, ChromeMotionState::TAB_SCROLL_DURATION_SECS);
            self.ensure_anim_timer();
            self.pending_hover = None;
            self.hovered_preview_tab = None;
            self.hovered_tooltip_target = HitTarget::None;
            self.deferred_ops.push(DeferredWinOp::CancelHoverTimerAndHide);
        } else {
            self.tab_wheel_accum = 0;
        }
    }

    pub(super) fn on_mouse_hwheel(&mut self, screen_x: i32, screen_y: i32, delta: i32) {
        if !self.layout.is_top_tabs {
            return;
        }
        self.on_mouse_wheel(screen_x, screen_y, -delta);
    }

    pub(super) fn take_deferred_ops(&mut self) -> Vec<DeferredWinOp> {
        std::mem::take(&mut self.deferred_ops)
    }

    pub(super) fn shutdown_resources(&mut self) {
        self.window_alive.store(false, Ordering::Release);
        self.update_cancel.store(true, Ordering::Release);
        self.anim_timer_running = false;
        self.vault_unlocked_until = None;
        self.pending_password_save = None;
        self.active_permission_request = None;
        self.pending_permission_queue.clear();
        self.private_completed_downloads.clear();
        self.last_recorded_history.clear();
        if let Some(drag) = self.tab_drag.take() {
            if let Some(target_hwnd) = drag.merge_target_hwnd {
                send_tab_drag_hover(target_hwnd, false, 0, 0);
            }
        }
        if let Some(hash) = self.last_copied_pw_sha256.take() {
            clear_clipboard_if_matches_sha256(self.hwnd, &hash);
        }
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_ID_MAINTENANCE);
            let _ = KillTimer(Some(self.hwnd), TIMER_ID_HOVER_PREVIEW);
            let _ = KillTimer(Some(self.hwnd), TIMER_ID_ANIM);
            let _ = KillTimer(Some(self.hwnd), TIMER_ID_CLIPBOARD_CLEAR);
            let _ = KillTimer(Some(self.hwnd), TIMER_ID_TOAST_HIDE);
            let _ = KillTimer(Some(self.hwnd), TIMER_ID_URL_AUTOCOMPLETE);
            let _ = KillTimer(Some(self.hwnd), TIMER_ID_SHIELD_THROTTLE);
            let _ = KillTimer(Some(self.hwnd), TIMER_ID_SIDEBAR_HOVER_EXPAND);
            let _ = KillTimer(Some(self.hwnd), TIMER_ID_SIDEBAR_HOVER_COLLAPSE);
            let _ = KillTimer(Some(self.hwnd), TIMER_ID_TAB_SWITCHER_CTRL);
            let _ = KillTimer(Some(self.hwnd), TIMER_ID_EXTERNAL_DROP_EXPIRY);
        }
        if let Some(ref db) = self.db {
            db.checkpoint_and_optimize();
        }
        self.webview.close_all();
    }
}

