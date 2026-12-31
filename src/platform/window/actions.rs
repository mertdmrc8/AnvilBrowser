use std::collections::BTreeSet;

use crate::adblock_engine::AdblockService;
use crate::config::TabBarPosition;
use crate::session::{NavHistory, SplitPane, SplitState, TabId};
use crate::ui::layout::{scale_px, Rect};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserAction {
    NewTab,
    NewNormalWindow,
    CloseTab,
    ReopenClosedTab,
    NextTab,
    PrevTab,
    /// 0-based tab index (`Ctrl+1` -> `0`, ..., `Ctrl+9` -> `8`).
    JumpToTab(usize),
    /// 0-based workspace index (`Ctrl+Alt+1` -> `0`, ..., `Ctrl+Alt+9` -> `8`).
    SwitchWorkspace(usize),
    PrevWorkspace,
    NextWorkspace,
    ClearBrowsingData,
    FocusUrlBar,
    CopyCleanUrl,
    OpenPasswordAutofill,
    OpenShortcuts,
    OpenCommandPalette,
    OpenTabSearch,
    ToggleReaderMode,
    OpenHistory,
    OpenDownloads,
    OpenSettingsPage,
    PrintPage,
    SavePage,
    TakeScreenshot,
    ViewSource,
    ToggleSidebar,
    ToggleSplitView,
    OpenFindBar,
    FindNext,
    FindPrev,
    Reload,
    HardReload,
    TogglePinTab,
    ToggleMuteTab,
    ToggleGameFlowMode,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToggleBookmark,
    ToggleBookmarksBar,
    OpenPrivateWindow,
    ToggleFullscreen,
    OpenDevTools,
    GoBack,
    GoForward,
    GoHome,
    Escape,
}

pub(super) const VK_TAB: u16 = 0x09;
pub(super) const VK_ESCAPE: u16 = 0x1B;
pub(super) const VK_PRIOR: u16 = 0x21;
pub(super) const VK_NEXT: u16 = 0x22;
pub(super) const VK_HOME: u16 = 0x24;
pub(super) const VK_LEFT: u16 = 0x25;
pub(super) const VK_RIGHT: u16 = 0x27;
pub(super) const VK_DELETE: u16 = 0x2E;
pub(super) const VK_0: u16 = 0x30;
pub(super) const VK_1: u16 = 0x31;
pub(super) const VK_9: u16 = 0x39;
pub(super) const VK_A: u16 = 0x41;
pub(super) const VK_B: u16 = 0x42;
pub(super) const VK_C: u16 = 0x43;
pub(super) const VK_D: u16 = 0x44;
pub(super) const VK_F: u16 = 0x46;
pub(super) const VK_G: u16 = 0x47;
pub(super) const VK_H: u16 = 0x48;
pub(super) const VK_J: u16 = 0x4A;
#[cfg(test)]
pub(super) const VK_K: u16 = 0x4B;
pub(super) const VK_L: u16 = 0x4C;
pub(super) const VK_M: u16 = 0x4D;
pub(super) const VK_N: u16 = 0x4E;
pub(super) const VK_P: u16 = 0x50;
pub(super) const VK_R: u16 = 0x52;
pub(super) const VK_S: u16 = 0x53;
pub(super) const VK_T: u16 = 0x54;
pub(super) const VK_U: u16 = 0x55;
pub(super) const VK_W: u16 = 0x57;
pub(super) const VK_X: u16 = 0x58;
pub(super) const VK_NUMPAD0: u16 = 0x60;
pub(super) const VK_ADD: u16 = 0x6B;
pub(super) const VK_SUBTRACT: u16 = 0x6D;
pub(super) const VK_DIVIDE: u16 = 0x6F;
pub(super) const VK_F3: u16 = 0x72;
pub(super) const VK_F5: u16 = 0x74;
pub(super) const VK_F6: u16 = 0x75;
pub(super) const VK_F11: u16 = 0x7A;
pub(super) const VK_F12: u16 = 0x7B;
pub(super) const VK_OEM_PLUS: u16 = 0xBB;
pub(super) const VK_OEM_COMMA: u16 = 0xBC;
pub(super) const VK_OEM_MINUS: u16 = 0xBD;
pub(super) const VK_OEM_2: u16 = 0xBF;

/// Single source-of-truth keyboard shortcut reference rendered in `anvil://settings#kisayollar`.
/// Each tuple is `(category_tr, action_tr, keys_tr)`.
pub const SHORTCUT_REFERENCE: &[(&str, &str, &str)] = &[
    // Sekmeler
    ("Sekmeler", "Yeni sekme aç", "Ctrl+T"),
    ("Sekmeler", "Sekmeyi kapat", "Ctrl+W"),
    ("Sekmeler", "Kapatılan son sekmeyi geri aç", "Ctrl+Shift+T"),
    ("Sekmeler", "Sonraki sekmeye geç", "Ctrl+Tab / Ctrl+PgDn"),
    ("Sekmeler", "Önceki sekmeye geç", "Ctrl+Shift+Tab / Ctrl+PgUp"),
    ("Sekmeler", "1–8. sekmeye atla (9: son sekme)", "Ctrl+1..9"),
    ("Sekmeler", "Sekmeyi sabitle / sabitlemeyi kaldır", "Alt+P"),
    ("Sekmeler", "Sekme sesini kapat / aç", "Alt+M"),
    ("Sekmeler", "Açık sekmelerde ara (tüm alanlar)", "Ctrl+Shift+A"),
    // Gezinme
    ("Gezinme", "Adres çubuğuna odaklan", "Ctrl+L / Alt+D / F6"),
    ("Gezinme", "Temiz bağlantıyı kopyala (izleme parametreleri olmadan)", "Ctrl+Shift+C"),
    ("Gezinme", "Yapıştır ve git (adres çubuğunda)", "Ctrl+Shift+V"),
    ("Gezinme", "Geri git", "Alt+Sol"),
    ("Gezinme", "İleri git", "Alt+Sağ"),
    ("Gezinme", "Ana sayfaya git", "Alt+Home"),
    ("Gezinme", "Sayfayı yenile", "Ctrl+R / F5"),
    ("Gezinme", "Önbelleksiz zorla yenile", "Ctrl+Shift+R / Ctrl+F5"),
    ("Gezinme", "Yer imi ekle / düzenle", "Ctrl+D"),
    // Görünüm & Bölünmüş
    ("Görünüm & Bölünmüş", "Bölünmüş görünümü aç / kapat", "Ctrl+Shift+S"),
    ("Görünüm & Bölünmüş", "Sol kenar çubuğunu aç / kapat", "Alt+S"),
    ("Görünüm & Bölünmüş", "Yer imleri çubuğunu göster / gizle", "Ctrl+Shift+B"),
    ("Görünüm & Bölünmüş", "Tam ekranı aç / kapat", "F11"),
    ("Görünüm & Bölünmüş", "Yakınlaştır", "Ctrl++"),
    ("Görünüm & Bölünmüş", "Uzaklaştır", "Ctrl+-"),
    ("Görünüm & Bölünmüş", "Yakınlaştırmayı sıfırla", "Ctrl+0"),
    ("Görünüm & Bölünmüş", "Oyun / Akış odak modu", "Ctrl+Alt+G"),
    ("Görünüm & Bölünmüş", "Okuyucu modunu aç / kapat", "Alt+R"),
    // Çalışma Alanları
    ("Çalışma Alanları", "Çalışma alanına geç (1–9)", "Ctrl+Alt+1..9"),
    ("Çalışma Alanları", "Önceki çalışma alanı", "Ctrl+Alt+Sol"),
    ("Çalışma Alanları", "Sonraki çalışma alanı", "Ctrl+Alt+Sağ"),
    // Araçlar
    ("Araçlar", "Komut paleti", "Ctrl+Shift+P"),
    ("Araçlar", "Klavye kısayolları rehberi", "Ctrl+/"),
    ("Araçlar", "Şifre otomatik doldurma seçici", "Ctrl+Shift+L"),
    ("Araçlar", "Sayfada bul", "Ctrl+F"),
    ("Araçlar", "Sonraki / önceki eşleşme", "Ctrl+G / Ctrl+Shift+G (F3 / Shift+F3)"),
    ("Araçlar", "Yeni pencere", "Ctrl+N"),
    ("Araçlar", "Yeni gizli pencere", "Ctrl+Shift+N"),
    ("Araçlar", "Geçmiş", "Ctrl+H"),
    ("Araçlar", "İndirmeler", "Ctrl+J"),
    ("Araçlar", "Ayarlar", "Ctrl+,"),
    ("Araçlar", "Tarama verilerini temizle", "Ctrl+Shift+Del"),
    ("Araçlar", "Ekran görüntüsü al", "Ctrl+Shift+X"),
    ("Araçlar", "Sayfayı yazdır", "Ctrl+P"),
    ("Araçlar", "Sayfayı farklı kaydet", "Ctrl+S"),
    ("Araçlar", "Sayfa kaynağını görüntüle", "Ctrl+U"),
    ("Araçlar", "Geliştirici araçları (DevTools)", "F12"),
];

/// Returns `true` when a dragged tab cursor has moved far enough outside the tab strip
/// or outside the browser client area to detach into a new independent window.
#[allow(clippy::too_many_arguments)]
pub fn should_detach_tab_drag(
    pt_x: i32,
    pt_y: i32,
    client_w: i32,
    client_h: i32,
    tab_bar_pos: TabBarPosition,
    rail_rect: Rect,
    top_bar_rect: Rect,
    dpi_scale: f32,
) -> bool {
    if pt_x < -8 || pt_y < -8 || pt_x > client_w + 8 || pt_y > client_h + 8 {
        return true;
    }
    let dpi = if dpi_scale.is_finite() {
        dpi_scale.clamp(1.0, 4.0)
    } else {
        1.0
    };
    let thresh = (52.0 * dpi).round() as i32;
    match tab_bar_pos {
        TabBarPosition::Left => !rail_rect.is_empty() && pt_x >= rail_rect.right() + thresh,
        TabBarPosition::Top => !top_bar_rect.is_empty() && pt_y >= top_bar_rect.bottom() + thresh,
    }
}

/// Computes the initial window rectangle, clamping any persisted bounds safely into `mon_work`
/// so unplugged secondary monitors never leave the window off-screen.
pub(crate) fn compute_restored_window_rect(
    saved: Option<(i32, i32, i32, i32)>,
    mon_work: Rect,
    default_w: i32,
    default_h: i32,
    min_w: i32,
    min_h: i32,
) -> Rect {
    let mw = mon_work.w.max(min_w);
    let mh = mon_work.h.max(min_h);
    let eff_min_w = min_w.min(mw);
    let eff_min_h = min_h.min(mh);
    if let Some((sx, sy, sw, sh)) = saved {
        if sw > 0 && sh > 0 {
            let final_w = sw.clamp(eff_min_w, mw);
            let final_h = sh.clamp(eff_min_h, mh);
            let max_x = (mon_work.right() - final_w).max(mon_work.x);
            let max_y = (mon_work.bottom() - final_h).max(mon_work.y);
            let final_x = sx.clamp(mon_work.x, max_x);
            let final_y = sy.clamp(mon_work.y, max_y);
            return Rect::new(final_x, final_y, final_w, final_h);
        }
    }
    let final_w = default_w.clamp(eff_min_w, mw);
    let final_h = default_h.clamp(eff_min_h, mh);
    let final_x = mon_work.x + (mw - final_w) / 2;
    let final_y = mon_work.y + (mh - final_h) / 2;
    Rect::new(final_x, final_y, final_w, final_h)
}

/// Returns which split pane contains `tab_id`, if any.
pub(crate) fn split_pane_for_tab(split: Option<SplitState>, tab_id: TabId) -> Option<SplitPane> {
    let s = split?;
    if s.left == tab_id {
        Some(SplitPane::Left)
    } else if s.right == tab_id {
        Some(SplitPane::Right)
    } else {
        None
    }
}

/// Maps a Win32 virtual-key code and modifier state to a browser shortcut action.
///
/// Leaves standard text-editing combos (`Ctrl+A/C/V/X/Z`) and unmodified typing keys as `None`
/// so native inputs handle them directly.
pub fn shortcut_to_action(vk: u16, ctrl: bool, shift: bool, alt: bool) -> Option<BrowserAction> {
    shortcut_to_action_with_char(vk, ctrl, shift, alt, false, None)
}

/// Layout-aware shortcut resolver that suppresses Windows `AltGr` chords (so international
/// characters such as Turkish Q/F `@`, `{`, `}`, `[`, `]`, `\`, `|`, `€`, `₺`, `~` never fire
/// browser shortcuts) and maps character keys (`+`, `=`, `-`, `,`) across layouts.
pub fn shortcut_to_action_with_char(
    vk: u16,
    ctrl: bool,
    shift: bool,
    alt: bool,
    alt_gr: bool,
    mapped_char: Option<char>,
) -> Option<BrowserAction> {
    if alt_gr {
        return None;
    }

    if ctrl && !alt {
        if let Some(ch) = mapped_char {
            match ch {
                '+' | '=' => return Some(BrowserAction::ZoomIn),
                '-' if !shift => return Some(BrowserAction::ZoomOut),
                ',' if !shift => return Some(BrowserAction::OpenSettingsPage),
                '/' | '?' => return Some(BrowserAction::OpenShortcuts),
                _ => {}
            }
        }
    }

    if ctrl && !shift && !alt {
        return match vk {
            VK_T => Some(BrowserAction::NewTab),
            VK_N => Some(BrowserAction::NewNormalWindow),
            VK_W => Some(BrowserAction::CloseTab),
            VK_TAB | VK_NEXT => Some(BrowserAction::NextTab),
            VK_PRIOR => Some(BrowserAction::PrevTab),
            VK_1..=VK_9 => Some(BrowserAction::JumpToTab((vk - VK_1) as usize)),
            VK_L => Some(BrowserAction::FocusUrlBar),
            VK_H => Some(BrowserAction::OpenHistory),
            VK_J => Some(BrowserAction::OpenDownloads),
            VK_OEM_COMMA => Some(BrowserAction::OpenSettingsPage),
            VK_DIVIDE | VK_OEM_2 => Some(BrowserAction::OpenShortcuts),
            VK_P => Some(BrowserAction::PrintPage),
            VK_S => Some(BrowserAction::SavePage),
            VK_U => Some(BrowserAction::ViewSource),
            VK_F => Some(BrowserAction::OpenFindBar),
            VK_G => Some(BrowserAction::FindNext),
            VK_R | VK_F5 => Some(if vk == VK_F5 {
                BrowserAction::HardReload
            } else {
                BrowserAction::Reload
            }),
            VK_OEM_PLUS | VK_ADD => Some(BrowserAction::ZoomIn),
            VK_OEM_MINUS | VK_SUBTRACT => Some(BrowserAction::ZoomOut),
            VK_0 | VK_NUMPAD0 => Some(BrowserAction::ZoomReset),
            VK_D => Some(BrowserAction::ToggleBookmark),
            _ => None,
        };
    }

    if ctrl && shift && !alt {
        return match vk {
            VK_A => Some(BrowserAction::OpenTabSearch),
            VK_T => Some(BrowserAction::ReopenClosedTab),
            VK_TAB => Some(BrowserAction::PrevTab),
            VK_B => Some(BrowserAction::ToggleBookmarksBar),
            VK_C => Some(BrowserAction::CopyCleanUrl),
            VK_L => Some(BrowserAction::OpenPasswordAutofill),
            VK_P => Some(BrowserAction::OpenCommandPalette),
            VK_S => Some(BrowserAction::ToggleSplitView),
            VK_X => Some(BrowserAction::TakeScreenshot),
            VK_N => Some(BrowserAction::OpenPrivateWindow),
            VK_R => Some(BrowserAction::HardReload),
            VK_G => Some(BrowserAction::FindPrev),
            VK_DELETE => Some(BrowserAction::ClearBrowsingData),
            // Allow Ctrl+Shift+= on US/Turkish layouts where '+' sits on the shifted '=' key.
            VK_OEM_PLUS => Some(BrowserAction::ZoomIn),
            _ => None,
        };
    }

    if ctrl && shift && alt {
        return match vk {
            VK_1..=VK_9 => Some(BrowserAction::SwitchWorkspace((vk - VK_1) as usize)),
            _ => None,
        };
    }

    if ctrl && alt && !shift {
        return match vk {
            VK_G => Some(BrowserAction::ToggleGameFlowMode),
            VK_1..=VK_9 => Some(BrowserAction::SwitchWorkspace((vk - VK_1) as usize)),
            VK_LEFT => Some(BrowserAction::PrevWorkspace),
            VK_RIGHT => Some(BrowserAction::NextWorkspace),
            _ => None,
        };
    }

    if alt && !ctrl && !shift {
        return match vk {
            VK_LEFT => Some(BrowserAction::GoBack),
            VK_RIGHT => Some(BrowserAction::GoForward),
            VK_HOME => Some(BrowserAction::GoHome),
            VK_D => Some(BrowserAction::FocusUrlBar),
            VK_S => Some(BrowserAction::ToggleSidebar),
            VK_P => Some(BrowserAction::TogglePinTab),
            VK_M => Some(BrowserAction::ToggleMuteTab),
            VK_R => Some(BrowserAction::ToggleReaderMode),
            _ => None,
        };
    }

    if shift && !ctrl && !alt {
        return match vk {
            VK_F3 => Some(BrowserAction::FindPrev),
            _ => None,
        };
    }

    if !ctrl && !shift && !alt {
        return match vk {
            VK_F3 => Some(BrowserAction::FindNext),
            VK_F5 => Some(BrowserAction::Reload),
            VK_F6 => Some(BrowserAction::FocusUrlBar),
            VK_F11 => Some(BrowserAction::ToggleFullscreen),
            VK_F12 => Some(BrowserAction::OpenDevTools),
            VK_ESCAPE => Some(BrowserAction::Escape),
            _ => None,
        };
    }

    None
}

/// Expands a bare single-label token on `Ctrl+Enter` into `https://www.<token>.com/`.
/// Leaves strings that contain URL/host delimiters, whitespace, control characters,
/// or leading/trailing `-` unchanged for normal omnibox resolution.
pub fn expand_ctrl_enter_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if !trimmed.is_empty()
        && !trimmed.starts_with('-')
        && !trimmed.ends_with('-')
        && !trimmed.contains(['.', ':', '/', '\\', '?', '#', '@'])
        && !trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        format!("https://www.{trimmed}.com/")
    } else {
        trimmed.to_string()
    }
}

/// Computes the native child `EDIT` rectangle inset cleanly inside `url_box` so text
/// never overlaps the left lock/globe icon, reader button, bookmark star button, or the right `"Gizli"` badge.
///
/// Mirrors `draw_url_box` geometry in `crate::ui::renderer`, `compute_url_bookmark_btn`,
/// and `compute_url_reader_btn`.
pub fn compute_url_edit_rect(
    url_box: Rect,
    dpi_scale: f32,
    is_private: bool,
    show_bookmark_star: bool,
    show_reader_btn: bool,
) -> Rect {
    if url_box.is_empty() {
        return Rect::ZERO;
    }
    let dpi = if dpi_scale.is_finite() {
        dpi_scale.clamp(1.0, 4.0)
    } else {
        1.0
    };
    let pad_x = scale_px(9, dpi);
    let icon_sz = scale_px(13, dpi).max(1);
    let text_x = url_box.x + pad_x + icon_sz + scale_px(7, dpi);
    let mut right_limit = url_box.right() - pad_x;
    if is_private && url_box.w >= scale_px(170, dpi) {
        let badge_w = scale_px(42, dpi);
        right_limit = right_limit - badge_w - scale_px(6, dpi);
    }
    let star_rect = crate::ui::layout::compute_url_bookmark_btn(url_box, dpi, show_bookmark_star);
    if !star_rect.is_empty() {
        right_limit = right_limit.min(star_rect.x - scale_px(4, dpi));
    }
    let reader_rect = crate::ui::layout::compute_url_reader_btn(
        url_box,
        dpi,
        show_reader_btn,
        star_rect,
        is_private,
    );
    if !reader_rect.is_empty() {
        right_limit = right_limit.min(reader_rect.x - scale_px(4, dpi));
    }
    let text_w = right_limit - text_x;
    let v_inset = scale_px(3, dpi);
    let edit_h = url_box.h - 2 * v_inset;
    if text_w <= 0 || edit_h <= 0 {
        return Rect::ZERO;
    }
    Rect::new(text_x, url_box.y + v_inset, text_w, edit_h)
}

/// Returns `true` when `AcceleratorKeyPressed` inside WebView2 should intercept `action`.
///
/// `Escape` and `SavePage` (`Ctrl+S`) are intentionally left unhandled inside WebView2 so HTML5
/// fullscreen exit, Unity Pointer Lock, web dialogs, and web app editors (Google Docs, Notion,
/// VS Code Web, Figma) receive them natively.
pub(crate) fn should_intercept_webview_accelerator(action: BrowserAction) -> bool {
    !matches!(action, BrowserAction::Escape | BrowserAction::SavePage)
}

/// Returns `true` when the main Win32 message loop should consume `Escape` instead of
/// forwarding it to WebView2 (only when URL edit, user `F11` fullscreen, or a popup is active).
pub(crate) fn should_consume_escape(
    url_edit_active: bool,
    user_fullscreen: bool,
    popup_active: bool,
) -> bool {
    url_edit_active || user_fullscreen || popup_active
}

fn nav_urls_equivalent(a: &str, b: &str) -> bool {
    let at = a.trim();
    let bt = b.trim();
    if at == bt {
        return true;
    }
    match (url::Url::parse(at), url::Url::parse(bt)) {
        (Ok(ua), Ok(ub)) => ua == ub,
        _ => false,
    }
}

/// Returns `true` when the main Win32 message loop should let the active popover window
/// (or its child edit control) handle the key directly instead of intercepting it globally.
pub(crate) fn should_let_popover_handle_key(
    action: BrowserAction,
    is_popover_target: bool,
) -> bool {
    action == BrowserAction::Escape && is_popover_target
}

/// Updates `history` for a `UrlChanged` notification, preserving in-place index and forward
/// history when a programmatic `JumpTabHistory` (or desynced Back/Forward) navigation is active
/// (including redirects), or stepping Back/Forward on native WebView2 history navigation.
pub(crate) fn apply_history_url_change(
    history: &mut NavHistory,
    new_url: &str,
    pending_dir: Option<i8>,
    pending_jump_idx: Option<usize>,
) {
    if let Some(idx) = pending_jump_idx {
        if let Some(slot) = history.entries.get_mut(idx) {
            *slot = new_url.to_string();
            history.index = idx;
            return;
        }
    }
    apply_pending_nav_direction(history, new_url, pending_dir);
}

/// Updates `history` for a `UrlChanged` notification, stepping Back/Forward instead of
/// pushing a duplicate when a native WebView2 `GoBack`/`GoForward` navigation was pending.
pub(crate) fn apply_pending_nav_direction(
    history: &mut NavHistory,
    new_url: &str,
    pending_dir: Option<i8>,
) {
    match pending_dir {
        Some(-1) if history.can_go_back() => {
            if let Some(prev) = history.entries.get(history.index - 1) {
                if nav_urls_equivalent(prev, new_url) {
                    let _ = history.go_back();
                    return;
                }
            }
            history.push_url(new_url);
        }
        Some(1) if history.can_go_forward() => {
            if let Some(next) = history.entries.get(history.index + 1) {
                if nav_urls_equivalent(next, new_url) {
                    let _ = history.go_forward();
                    return;
                }
            }
            history.push_url(new_url);
        }
        _ => history.push_url(new_url),
    }
}

pub(crate) fn step_history_if_about_blank_home(
    history: &mut NavHistory,
    url: &str,
    pending_dir: Option<i8>,
) -> bool {
    if !crate::platform::webview::is_about_blank_url(url) {
        return false;
    }
    let Some(dir) = pending_dir else {
        return false;
    };
    if target_history_is_home(history, dir) {
        if dir < 0 {
            let _ = history.go_back();
        } else {
            let _ = history.go_forward();
        }
        return true;
    }
    false
}

pub(crate) fn target_history_is_home(history: &NavHistory, dir: i8) -> bool {
    if dir < 0 {
        history.can_go_back()
            && history
                .entries
                .get(history.index - 1)
                .is_some_and(|u| crate::config::is_internal_url(u))
    } else if dir > 0 {
        history.can_go_forward()
            && history
                .entries
                .get(history.index + 1)
                .is_some_and(|u| crate::config::is_internal_url(u))
    } else {
        false
    }
}

pub(crate) fn favicon_source_matches_tab(source_url: &str, tab_url: &str) -> bool {
    match (
        crate::url_input::extract_domain(source_url),
        crate::url_input::extract_domain(tab_url),
    ) {
        (Some(src_dom), Some(tab_dom)) => src_dom == tab_dom,
        _ => false,
    }
}

/// Computes the zoom factor to apply when a tab transitions from `old_url` to `new_url`.
/// Returns `None` when the normalized host did not change (so manual zoom is preserved across
/// sub-navigations on the same domain) or when the target zoom already matches `current_zoom`.
pub(crate) fn compute_zoom_on_url_change(
    old_url: &str,
    new_url: &str,
    current_zoom: f64,
    default_zoom: f64,
    lookup_host_zoom: impl FnOnce(&str) -> Option<f64>,
) -> Option<f64> {
    let old_host = crate::storage::normalize_site_zoom_host(old_url);
    let new_host = crate::storage::normalize_site_zoom_host(new_url);
    if old_host == new_host {
        return None;
    }
    let target = new_host
        .as_deref()
        .and_then(lookup_host_zoom)
        .unwrap_or(default_zoom);
    if (target - current_zoom).abs() < 0.005 {
        None
    } else {
        Some(target)
    }
}

/// Toggles adblock pause for `page_url`/`clicked_domain` using the same subdomain/`www.`
/// matching semantics as [`AdblockService::is_page_paused`].
///
/// When `page_url` is currently paused, every matching entry is removed so toggling on
/// `www.example.com` cleanly unpauses `example.com`. When enabling pause, strips a single
/// leading `www.` prefix if the remainder still contains a dot.
pub(crate) fn toggle_adblock_paused_domain(
    paused: &mut BTreeSet<String>,
    page_url: &str,
    clicked_domain: &str,
) {
    let normalized_clicked = clicked_domain
        .trim()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let effective_url = if !page_url.trim().is_empty() {
        page_url.to_string()
    } else if !normalized_clicked.is_empty() {
        format!("https://{normalized_clicked}/")
    } else {
        return;
    };

    if AdblockService::is_page_paused(&effective_url, paused) {
        paused.retain(|entry| {
            let mut single = BTreeSet::new();
            single.insert(entry.clone());
            !AdblockService::is_page_paused(&effective_url, &single)
        });
    } else if !normalized_clicked.is_empty() {
        let canonical = normalized_clicked
            .strip_prefix("www.")
            .filter(|rest| rest.contains('.'))
            .unwrap_or(&normalized_clicked)
            .to_string();
        paused.insert(canonical);
    }
}
