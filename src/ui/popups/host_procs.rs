use std::cell::RefCell;
use std::mem::size_of;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, ScreenToClient, SetBkColor, SetTextColor, HDC,
    PAINTSTRUCT,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW,
    GetWindowTextLengthW, GetWindowTextW, IsChild, IsWindow, LoadCursorW, SendMessageW, SetCursor,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowTextW, ShowWindow, GWLP_USERDATA,
    HTCLIENT, HTTRANSPARENT, IDC_ARROW, IDC_HAND, MA_NOACTIVATE, SW_HIDE, WA_INACTIVE,
    WM_ACTIVATE, WM_CHAR, WM_COMMAND, WM_CTLCOLOREDIT, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCDESTROY, WM_NCHITTEST, WM_PAINT,
    WM_SETCURSOR, WM_TIMER,
};
use windows_core::HSTRING;

use crate::theme::{theme_by_id, Color};
use crate::ui::layout::scale_px;

use super::layout::{build_popover_regions_with_scroll, hit_test_region_index_scrolled};
use super::render::{render_find_bar_bgra_ex_into, render_popover_bgra_scrolled_sel_into};
use super::{
    compute_find_bar_controls, hit_test_popover_scrolled, PopupAction, PopupKind,
};


use super::host::*;

pub(super) unsafe extern "system" fn hover_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let _ = with_state::<HoverState, _>(hwnd, |st| {
                blit_bgra(hdc, &st.bgra, st.width, st.height);
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_ID_POPUP_ANIM {
                let step = with_state::<HoverState, _>(hwnd, |st| st.anim.step()).flatten();
                apply_reveal_step(hwnd, step);
            }
            LRESULT(0)
        }
        WM_NCDESTROY => {
            stop_reveal_timer(hwnd);
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<HoverState>;
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub(super) unsafe extern "system" fn status_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let _ = with_state::<StatusState, _>(hwnd, |st| {
                blit_bgra(hdc, &st.bgra, st.width, st.height);
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_NCDESTROY => {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<StatusState>;
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub(super) fn interactive_region_indices(
    kind: &PopupKind,
    regions: &[super::HitRegion],
) -> Vec<usize> {
    if matches!(kind, PopupKind::PasswordsPopover) {
        let autofill: Vec<usize> = regions
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                matches!(r.action, Some(PopupAction::AutofillPassword(_))).then_some(i)
            })
            .collect();
        if !autofill.is_empty() {
            return autofill;
        }
    }
    if matches!(kind, PopupKind::TabSearch { .. }) {
        return regions
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                (r.action.is_some()
                    && !matches!(r.action, Some(PopupAction::CloseTabFromSearch(_))))
                .then_some(i)
            })
            .collect();
    }
    regions
        .iter()
        .enumerate()
        .filter_map(|(i, r)| r.action.as_ref().map(|_| i))
        .collect()
}

pub(super) fn move_state_selection(st: &mut PopoverState, delta: isize) -> bool {
    let (Some(ref kind), Some(ref data)) = (&st.kind, &st.data) else {
        return false;
    };
    let (regions, max_scroll, content_clip) = build_popover_regions_with_scroll(
        kind,
        data,
        st.width as i32,
        st.height as i32,
        st.dpi_scale,
        st.scroll_offset,
    );
    let interactive = interactive_region_indices(kind, &regions);
    if interactive.is_empty() {
        return false;
    }
    let next_pos = match st
        .selected_idx
        .and_then(|sel| interactive.iter().position(|&i| i == sel))
    {
        Some(cur) => {
            let len = interactive.len() as isize;
            (cur as isize + delta).rem_euclid(len) as usize
        }
        None if delta >= 0 => 0,
        None => interactive.len() - 1,
    };
    let next_idx = interactive[next_pos];
    st.selected_idx = Some(next_idx);
    st.max_scroll = max_scroll;
    if let Some(clip) = content_clip {
        if let Some(reg) = regions.get(next_idx) {
            if reg.clip.is_some() {
                if reg.rect.y < clip.y {
                    st.scroll_offset =
                        (st.scroll_offset - (clip.y - reg.rect.y)).clamp(0, max_scroll);
                } else if reg.rect.bottom() > clip.bottom() {
                    st.scroll_offset = (st.scroll_offset + (reg.rect.bottom() - clip.bottom()))
                        .clamp(0, max_scroll);
                }
            }
        }
    }
    let theme = theme_by_id(st.theme_id);
    render_popover_bgra_scrolled_sel_into(
        kind,
        data,
        theme,
        st.dpi_scale,
        st.width,
        st.height,
        st.hovered_idx,
        st.selected_idx,
        st.scroll_offset,
        &mut st.bgra,
    );
    true
}

pub(super) fn trigger_selected_popover_state(st: &PopoverState, fallback_first: bool) -> bool {
    let (Some(ref kind), Some(ref data)) = (&st.kind, &st.data) else {
        return false;
    };
    let (regions, _, _) = build_popover_regions_with_scroll(
        kind,
        data,
        st.width as i32,
        st.height as i32,
        st.dpi_scale,
        st.scroll_offset,
    );
    let idx = st.selected_idx.or_else(|| {
        if fallback_first {
            interactive_region_indices(kind, &regions).into_iter().next()
        } else {
            None
        }
    });
    if let Some(action) = idx.and_then(|i| regions.get(i)).and_then(|r| r.action.clone()) {
        let _ = st.action_tx.send(action);
        (st.wake_ui)();
        true
    } else {
        false
    }
}

pub(super) unsafe extern "system" fn popover_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => {
            let is_auto = with_state::<PopoverState, _>(hwnd, |st| {
                matches!(st.kind, Some(PopupKind::Autocomplete))
            })
            .unwrap_or(false);
            if is_auto {
                LRESULT(MA_NOACTIVATE as isize)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_ACTIVATE => {
            let state = (wparam.0 & 0xFFFF) as u32;
            if state == WA_INACTIVE {
                let fg = GetForegroundWindow();
                let next_hwnd = HWND(lparam.0 as *mut _);
                let (should_hide, reassert_focus) = with_state::<PopoverState, _>(hwnd, |st| {
                    let is_auto = matches!(st.kind, Some(PopupKind::Autocomplete));
                    if !is_auto && st.open_flag.get() {
                        let within_grace = !st.reasserted_focus
                            && st
                                .opened_at
                                .is_some_and(|t| t.elapsed() < Duration::from_millis(160));
                        let owner = st.owner_hwnd;
                        let owned_handoff = next_hwnd == owner
                            || fg == owner
                            || (!fg.0.is_null() && IsChild(owner, fg).as_bool())
                            || (!next_hwnd.0.is_null() && IsChild(owner, next_hwnd).as_bool());
                        if within_grace && owned_handoff {
                            st.reasserted_focus = true;
                            return (false, true);
                        }
                        if let Some(prev_kind) = st.kind.take() {
                            let action = match prev_kind {
                                PopupKind::PermissionPopover(ref perm) => {
                                    PopupAction::PermissionDismissed(perm.request_id)
                                }
                                _ => PopupAction::PopupHidden,
                            };
                            let _ = st.action_tx.send(action);
                            (st.wake_ui)();
                            if let Ok(mut slot) = st.last_deactivated.try_borrow_mut() {
                                *slot = Some((prev_kind, Instant::now()));
                            }
                        }
                        st.data = None;
                        st.hovered_idx = None;
                        st.selected_idx = None;
                        st.wheel_accum = 0;
                        st.opened_at = None;
                        st.reasserted_focus = false;
                        st.anim.cancel();
                        st.open_flag.set(false);
                        st.palette_suppress_en_change = true;
                        let _ = SetWindowTextW(st.palette_edit_hwnd, &HSTRING::from(""));
                        let _ = ShowWindow(st.palette_edit_hwnd, SW_HIDE);
                        st.palette_suppress_en_change = false;
                        (true, false)
                    } else {
                        (false, false)
                    }
                })
                .unwrap_or((false, false));
                if reassert_focus {
                    let ok = IsWindow(Some(hwnd)).as_bool()
                        && SetForegroundWindow(hwnd).as_bool();
                    if !ok {
                        let _ = with_state::<PopoverState, _>(hwnd, |st| {
                            if let Some(prev_kind) = st.kind.take() {
                                let action = match prev_kind {
                                    PopupKind::PermissionPopover(ref perm) => {
                                        PopupAction::PermissionDismissed(perm.request_id)
                                    }
                                    _ => PopupAction::PopupHidden,
                                };
                                let _ = st.action_tx.send(action);
                                (st.wake_ui)();
                                if let Ok(mut slot) = st.last_deactivated.try_borrow_mut() {
                                    *slot = Some((prev_kind, Instant::now()));
                                }
                            }
                            st.data = None;
                            st.hovered_idx = None;
                            st.selected_idx = None;
                            st.wheel_accum = 0;
                            st.opened_at = None;
                            st.reasserted_focus = false;
                            st.anim.cancel();
                            st.open_flag.set(false);
                            st.palette_suppress_en_change = true;
                            let _ = SetWindowTextW(st.palette_edit_hwnd, &HSTRING::from(""));
                            let _ = ShowWindow(st.palette_edit_hwnd, SW_HIDE);
                            st.palette_suppress_en_change = false;
                        });
                        stop_reveal_timer(hwnd);
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                } else if should_hide {
                    stop_reveal_timer(hwnd);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut _);
            if let Some(brush_raw) = with_state::<PopoverState, _>(hwnd, |st| {
                if lparam.0 == st.palette_edit_hwnd.0 as isize {
                    SetBkColor(hdc, COLORREF(st.palette_edit_style.bg_color.get()));
                    SetTextColor(hdc, COLORREF(st.palette_edit_style.fg_color.get()));
                    st.palette_edit_style.brush.get()
                } else {
                    0
                }
            }) {
                if brush_raw != 0 {
                    return LRESULT(brush_raw);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_COMMAND => {
            let ctrl_id = wparam.0 & 0xFFFF;
            let notify = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if ctrl_id == PALETTE_EDIT_CTRL_ID && notify == EN_CHANGE {
                let _ = with_state::<PopoverState, _>(hwnd, |st| {
                    if !st.palette_suppress_en_change {
                        if let Some(ref mut kind) = st.kind {
                            let text = read_hwnd_text(st.palette_edit_hwnd);
                            if let Some(action) = sync_popover_edit_input(kind, text) {
                                let _ = st.action_tx.send(action);
                                (st.wake_ui)();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let _ = with_state::<PopoverState, _>(hwnd, |st| {
                blit_bgra(hdc, &st.bgra, st.width, st.height);
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if wparam.0 == hwnd.0 as usize && (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let mut pt = POINT::default();
                let is_interactive = if GetCursorPos(&mut pt).is_ok()
                    && ScreenToClient(hwnd, &mut pt).as_bool()
                {
                    with_state::<PopoverState, _>(hwnd, |st| {
                        let (Some(ref kind), Some(ref data)) = (&st.kind, &st.data) else {
                            return false;
                        };
                        hit_test_region_index_scrolled(
                            kind,
                            data,
                            st.width as i32,
                            st.height as i32,
                            st.dpi_scale,
                            st.scroll_offset,
                            pt.x,
                            pt.y,
                        )
                        .is_some()
                    })
                    .unwrap_or(false)
                } else {
                    with_state::<PopoverState, _>(hwnd, |st| st.hovered_idx.is_some())
                        .unwrap_or(false)
                };
                let cursor_id = if is_interactive { IDC_HAND } else { IDC_ARROW };
                if let Ok(cursor) = LoadCursorW(None, cursor_id) {
                    SetCursor(Some(cursor));
                }
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let dirty = with_state::<PopoverState, _>(hwnd, |st| {
                if !st.tracking_leave {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    if TrackMouseEvent(&mut tme).is_ok() {
                        st.tracking_leave = true;
                    }
                }
                let (Some(ref kind), Some(ref data)) = (&st.kind, &st.data) else {
                    return false;
                };
                let next = hit_test_region_index_scrolled(
                    kind,
                    data,
                    st.width as i32,
                    st.height as i32,
                    st.dpi_scale,
                    st.scroll_offset,
                    x,
                    y,
                );
                if next != st.hovered_idx {
                    st.hovered_idx = next;
                    let theme = theme_by_id(st.theme_id);
                    render_popover_bgra_scrolled_sel_into(
                        kind,
                        data,
                        theme,
                        st.dpi_scale,
                        st.width,
                        st.height,
                        next,
                        st.selected_idx,
                        st.scroll_offset,
                        &mut st.bgra,
                    );
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false);
            if dirty {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let dirty = with_state::<PopoverState, _>(hwnd, |st| {
                if st.max_scroll <= 0 {
                    return false;
                }
                let (Some(ref kind), Some(ref data)) = (&st.kind, &st.data) else {
                    return false;
                };
                let step = scale_px(40, st.dpi_scale).max(16) as i64;
                st.wheel_accum = st.wheel_accum.saturating_add(delta);
                let scroll_delta = -((st.wheel_accum as i64 * step) / 120) as i32;
                if scroll_delta == 0 {
                    return false;
                }
                let consumed = ((scroll_delta as i64 * 120) / step) as i32;
                st.wheel_accum = st.wheel_accum.saturating_add(consumed);
                let next_scroll = (st.scroll_offset.saturating_add(scroll_delta))
                    .clamp(0, st.max_scroll);
                if next_scroll == st.scroll_offset {
                    st.wheel_accum = 0;
                    return false;
                }
                st.scroll_offset = next_scroll;
                st.hovered_idx = None;
                let theme = theme_by_id(st.theme_id);
                render_popover_bgra_scrolled_sel_into(
                    kind,
                    data,
                    theme,
                    st.dpi_scale,
                    st.width,
                    st.height,
                    None,
                    st.selected_idx,
                    next_scroll,
                    &mut st.bgra,
                );
                true
            })
            .unwrap_or(false);
            if dirty {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let dirty = with_state::<PopoverState, _>(hwnd, |st| {
                st.tracking_leave = false;
                if st.hovered_idx.take().is_some() {
                    if let (Some(ref kind), Some(ref data)) = (&st.kind, &st.data) {
                        let theme = theme_by_id(st.theme_id);
                        render_popover_bgra_scrolled_sel_into(
                            kind,
                            data,
                            theme,
                            st.dpi_scale,
                            st.width,
                            st.height,
                            None,
                            st.selected_idx,
                            st.scroll_offset,
                            &mut st.bgra,
                        );
                        return true;
                    }
                }
                false
            })
            .unwrap_or(false);
            if dirty {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let _ = with_state::<PopoverState, _>(hwnd, |st| {
                let (Some(ref kind), Some(ref data)) = (&st.kind, &st.data) else {
                    return;
                };
                if let Some(action) = hit_test_popover_scrolled(
                    kind,
                    data,
                    st.width as i32,
                    st.height as i32,
                    st.dpi_scale,
                    st.scroll_offset,
                    x,
                    y,
                ) {
                    let _ = st.action_tx.send(action);
                    (st.wake_ui)();
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == 0x1B {
                let should_hide = with_state::<PopoverState, _>(hwnd, |st| {
                    let was_open = st.open_flag.get();
                    let prev_kind = st.kind.take();
                    st.data = None;
                    st.hovered_idx = None;
                    st.selected_idx = None;
                    st.wheel_accum = 0;
                    st.opened_at = None;
                    st.reasserted_focus = false;
                    st.anim.cancel();
                    st.open_flag.set(false);
                    st.palette_suppress_en_change = true;
                    let _ = SetWindowTextW(st.palette_edit_hwnd, &HSTRING::from(""));
                    let _ = ShowWindow(st.palette_edit_hwnd, SW_HIDE);
                    st.palette_suppress_en_change = false;
                    if let Some(PopupKind::PermissionPopover(perm)) = prev_kind {
                        let _ = st
                            .action_tx
                            .send(PopupAction::PermissionDismissed(perm.request_id));
                    } else {
                        let _ = st.action_tx.send(PopupAction::Dismiss);
                    }
                    (st.wake_ui)();
                    was_open
                })
                .unwrap_or(false);
                if should_hide {
                    stop_reveal_timer(hwnd);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                return LRESULT(0);
            }
            if vk == 0x28 || vk == 0x26 || vk == 0x09 || vk == 0x25 || vk == 0x27 {
                let delta = if vk == 0x26
                    || vk == 0x25
                    || (vk == 0x09 && GetKeyState(VK_SHIFT.0 as i32) < 0)
                {
                    -1
                } else {
                    1
                };
                let dirty = with_state::<PopoverState, _>(hwnd, |st| {
                    if let Some(PopupKind::TabSwitcher { items, selected }) = st.kind.as_mut() {
                        if !items.is_empty() {
                            let len = items.len() as isize;
                            *selected = (*selected as isize + delta).rem_euclid(len) as usize;
                            let next_sel = *selected;
                            if let Some(ref data) = st.data {
                                let (regions, _, _) = build_popover_regions_with_scroll(
                                    st.kind.as_ref().unwrap(),
                                    data,
                                    st.width as i32,
                                    st.height as i32,
                                    st.dpi_scale,
                                    st.scroll_offset,
                                );
                                st.selected_idx = regions.iter().position(|r| {
                                    matches!(
                                        r.kind,
                                        super::RegionKind::TabSwitcherCard {
                                            is_selected: true,
                                            ..
                                        }
                                    )
                                });
                                let theme = theme_by_id(st.theme_id);
                                render_popover_bgra_scrolled_sel_into(
                                    st.kind.as_ref().unwrap(),
                                    data,
                                    theme,
                                    st.dpi_scale,
                                    st.width,
                                    st.height,
                                    st.hovered_idx,
                                    st.selected_idx,
                                    st.scroll_offset,
                                    &mut st.bgra,
                                );
                                let _ = st.action_tx.send(PopupAction::TabSwitcherSelect(next_sel));
                                (st.wake_ui)();
                                return true;
                            }
                        }
                        return false;
                    }
                    move_state_selection(st, delta)
                })
                .unwrap_or(false);
                if dirty {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                return LRESULT(0);
            }
            if vk == 0x0D || vk == 0x20 {
                let triggered = with_state::<PopoverState, _>(hwnd, |st| {
                    trigger_selected_popover_state(st, false)
                })
                .unwrap_or(false);
                if triggered {
                    return LRESULT(0);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_ID_POPUP_ANIM {
                let step = with_state::<PopoverState, _>(hwnd, |st| st.anim.step()).flatten();
                apply_reveal_step(hwnd, step);
            }
            LRESULT(0)
        }
        WM_NCDESTROY => {
            stop_reveal_timer(hwnd);
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<PopoverState>;
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let boxed = Box::from_raw(ptr);
                if let Ok(st) = boxed.try_borrow() {
                    st.palette_edit_style.destroy(st.palette_edit_hwnd);
                }
                drop(boxed);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub(super) unsafe extern "system" fn find_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let _ = with_state::<FindBarState, _>(hwnd, |st| {
                blit_bgra(hdc, &st.bgra, st.width, st.height);
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut _);
            if let Some(brush_raw) = with_state::<FindBarState, _>(hwnd, |st| {
                if lparam.0 == st.edit_hwnd.0 as isize {
                    SetBkColor(hdc, COLORREF(st.edit_style.bg_color.get()));
                    SetTextColor(hdc, COLORREF(st.edit_style.fg_color.get()));
                    st.edit_style.brush.get()
                } else {
                    0
                }
            }) {
                if brush_raw != 0 {
                    return LRESULT(brush_raw);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_COMMAND => {
            let ctrl_id = wparam.0 & 0xFFFF;
            let notify = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if ctrl_id == FIND_EDIT_CTRL_ID && notify == EN_CHANGE {
                let outcome = with_state::<FindBarState, _>(hwnd, |st| {
                    if !st.suppress_en_change {
                        let query = read_hwnd_text(st.edit_hwnd);
                        let is_empty = query.is_empty();
                        st.last_query_nonempty = !is_empty;
                        if is_empty {
                            st.match_current = 0;
                            st.match_total = 0;
                            st.debounce_pending = false;
                            let _ = st.action_tx.send(PopupAction::FindQuery {
                                query,
                                forward: true,
                                is_incremental: true,
                            });
                            (st.wake_ui)();
                        } else {
                            st.debounce_pending = true;
                        }
                        let text = st.match_text();
                        render_find_bar_bgra_ex_into(
                            theme_by_id(st.theme_id),
                            st.dpi_scale,
                            st.width,
                            st.height,
                            st.hovered_btn,
                            st.case_sensitive,
                            &text,
                            &mut st.bgra,
                        );
                        return Some(!is_empty);
                    }
                    None
                })
                .flatten();
                if let Some(arm_debounce) = outcome {
                    if arm_debounce {
                        let _ = SetTimer(Some(hwnd), TIMER_ID_FIND_DEBOUNCE, FIND_DEBOUNCE_MS, None);
                    } else {
                        stop_find_debounce_timer(hwnd);
                    }
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if wparam.0 == hwnd.0 as usize && (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let mut pt = POINT::default();
                let is_interactive = if GetCursorPos(&mut pt).is_ok()
                    && ScreenToClient(hwnd, &mut pt).as_bool()
                {
                    with_state::<FindBarState, _>(hwnd, |st| {
                        let (_, _, case_r, prev_r, next_r, close_r) = compute_find_bar_controls(
                            st.width as i32,
                            st.height as i32,
                            st.dpi_scale,
                        );
                        case_r.contains(pt.x, pt.y)
                            || prev_r.contains(pt.x, pt.y)
                            || next_r.contains(pt.x, pt.y)
                            || close_r.contains(pt.x, pt.y)
                    })
                    .unwrap_or(false)
                } else {
                    with_state::<FindBarState, _>(hwnd, |st| st.hovered_btn.is_some())
                        .unwrap_or(false)
                };
                let cursor_id = if is_interactive { IDC_HAND } else { IDC_ARROW };
                if let Ok(cursor) = LoadCursorW(None, cursor_id) {
                    SetCursor(Some(cursor));
                }
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let dirty = with_state::<FindBarState, _>(hwnd, |st| {
                if !st.tracking_leave {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    if TrackMouseEvent(&mut tme).is_ok() {
                        st.tracking_leave = true;
                    }
                }
                let (_, _, case_r, prev_r, next_r, close_r) =
                    compute_find_bar_controls(st.width as i32, st.height as i32, st.dpi_scale);
                let next = if prev_r.contains(x, y) {
                    Some(0)
                } else if next_r.contains(x, y) {
                    Some(1)
                } else if close_r.contains(x, y) {
                    Some(2)
                } else if case_r.contains(x, y) {
                    Some(3)
                } else {
                    None
                };
                if next != st.hovered_btn {
                    st.hovered_btn = next;
                    let text = st.match_text();
                    render_find_bar_bgra_ex_into(
                        theme_by_id(st.theme_id),
                        st.dpi_scale,
                        st.width,
                        st.height,
                        next,
                        st.case_sensitive,
                        &text,
                        &mut st.bgra,
                    );
                    true
                } else {
                    false
                }
            })
            .unwrap_or(false);
            if dirty {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let dirty = with_state::<FindBarState, _>(hwnd, |st| {
                st.tracking_leave = false;
                if st.hovered_btn.take().is_some() {
                    let text = st.match_text();
                    render_find_bar_bgra_ex_into(
                        theme_by_id(st.theme_id),
                        st.dpi_scale,
                        st.width,
                        st.height,
                        None,
                        st.case_sensitive,
                        &text,
                        &mut st.bgra,
                    );
                    return true;
                }
                false
            })
            .unwrap_or(false);
            if dirty {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == 0x1B {
                stop_find_debounce_timer(hwnd);
                let _ = with_state::<FindBarState, _>(hwnd, |st| {
                    st.debounce_pending = false;
                    let _ = st.action_tx.send(PopupAction::CloseFindBar);
                    (st.wake_ui)();
                });
                return LRESULT(0);
            }
            if vk == 0x0D {
                let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
                stop_find_debounce_timer(hwnd);
                let _ = with_state::<FindBarState, _>(hwnd, |st| {
                    st.debounce_pending = false;
                    let query = read_hwnd_text(st.edit_hwnd);
                    let _ = st.action_tx.send(PopupAction::FindQuery {
                        query,
                        forward: !shift,
                        is_incremental: false,
                    });
                    (st.wake_ui)();
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let _ = with_state::<FindBarState, _>(hwnd, |st| {
                let (_, _, case_r, prev_r, next_r, close_r) =
                    compute_find_bar_controls(st.width as i32, st.height as i32, st.dpi_scale);
                if case_r.contains(x, y) {
                    stop_find_debounce_timer(hwnd);
                    st.debounce_pending = false;
                    let _ = st.action_tx.send(PopupAction::FindToggleCase);
                    (st.wake_ui)();
                    let _ = SetFocus(Some(st.edit_hwnd));
                } else if prev_r.contains(x, y) {
                    stop_find_debounce_timer(hwnd);
                    st.debounce_pending = false;
                    let query = read_hwnd_text(st.edit_hwnd);
                    let _ = st.action_tx.send(PopupAction::FindQuery {
                        query,
                        forward: false,
                        is_incremental: false,
                    });
                    (st.wake_ui)();
                    let _ = SetFocus(Some(st.edit_hwnd));
                } else if next_r.contains(x, y) {
                    stop_find_debounce_timer(hwnd);
                    st.debounce_pending = false;
                    let query = read_hwnd_text(st.edit_hwnd);
                    let _ = st.action_tx.send(PopupAction::FindQuery {
                        query,
                        forward: true,
                        is_incremental: false,
                    });
                    (st.wake_ui)();
                    let _ = SetFocus(Some(st.edit_hwnd));
                } else if close_r.contains(x, y) {
                    stop_find_debounce_timer(hwnd);
                    st.debounce_pending = false;
                    let _ = st.action_tx.send(PopupAction::CloseFindBar);
                    (st.wake_ui)();
                }
            });
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_ID_POPUP_ANIM {
                let step = with_state::<FindBarState, _>(hwnd, |st| st.anim.step()).flatten();
                apply_reveal_step(hwnd, step);
            } else if wparam.0 == TIMER_ID_FIND_DEBOUNCE {
                stop_find_debounce_timer(hwnd);
                let _ = with_state::<FindBarState, _>(hwnd, |st| {
                    if st.debounce_pending {
                        st.debounce_pending = false;
                        let query = read_hwnd_text(st.edit_hwnd);
                        let _ = st.action_tx.send(PopupAction::FindQuery {
                            query,
                            forward: true,
                            is_incremental: true,
                        });
                        (st.wake_ui)();
                    }
                });
            }
            LRESULT(0)
        }
        WM_NCDESTROY => {
            stop_reveal_timer(hwnd);
            stop_find_debounce_timer(hwnd);
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut RefCell<FindBarState>;
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let boxed = Box::from_raw(ptr);
                if let Ok(st) = boxed.try_borrow() {
                    st.edit_style.destroy(st.edit_hwnd);
                }
                drop(boxed);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub(super) unsafe extern "system" fn palette_edit_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    uid_subclass: usize,
    dw_ref_data: usize,
) -> LRESULT {
    let pop_hwnd = HWND(dw_ref_data as *mut _);
    match msg {
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let alt = GetKeyState(VK_MENU.0 as i32) < 0;
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let is_form_input = with_state::<PopoverState, _>(pop_hwnd, |st| {
                matches!(
                    st.kind,
                    Some(
                        PopupKind::BookmarkPopover(_)
                            | PopupKind::WorkspaceContextMenu { renaming: true, .. }
                            | PopupKind::TabGroupContextMenu { renaming: true, .. }
                    )
                )
            })
            .unwrap_or(false);
            if !is_form_input && (vk == 0x26 || vk == 0x28 || vk == 0x09) {
                let delta = if vk == 0x26 || (vk == 0x09 && shift) {
                    -1
                } else {
                    1
                };
                let dirty = with_state::<PopoverState, _>(pop_hwnd, |st| {
                    move_state_selection(st, delta)
                })
                .unwrap_or(false);
                if dirty {
                    let _ = InvalidateRect(Some(pop_hwnd), None, false);
                }
                return LRESULT(0);
            }
            if vk == 0x0D {
                let _ = with_state::<PopoverState, _>(pop_hwnd, |st| {
                    if let Some(PopupKind::BookmarkPopover(ref bm)) = st.kind {
                        let text = read_hwnd_text(hwnd);
                        let action = if bm.creating_folder {
                            PopupAction::BookmarkCreateFolder(text)
                        } else {
                            PopupAction::UpdateBookmarkMeta {
                                url: bm.url.clone(),
                                title: text,
                                group_name: bm.current_group.clone(),
                            }
                        };
                        let _ = st.action_tx.send(action);
                        (st.wake_ui)();
                    } else if let Some(PopupKind::WorkspaceContextMenu {
                        workspace_id,
                        renaming: true,
                        ..
                    }) = st.kind
                    {
                        let text = read_hwnd_text(hwnd);
                        let _ = st
                            .action_tx
                            .send(PopupAction::RenameWorkspace(workspace_id, text));
                        (st.wake_ui)();
                    } else if let Some(PopupKind::TabGroupContextMenu {
                        group_id,
                        renaming: true,
                        ..
                    }) = st.kind
                    {
                        let text = read_hwnd_text(hwnd);
                        let _ = st
                            .action_tx
                            .send(PopupAction::RenameTabGroup(group_id, text));
                        (st.wake_ui)();
                    } else {
                        trigger_selected_popover_state(st, true);
                    }
                });
                return LRESULT(0);
            }
            if vk == 0x1B {
                let _ = with_state::<PopoverState, _>(pop_hwnd, |st| {
                    let action = match &st.kind {
                        Some(PopupKind::BookmarkPopover(bm)) if bm.creating_folder => {
                            PopupAction::BookmarkToggleNewFolder(false)
                        }
                        _ => PopupAction::Dismiss,
                    };
                    let _ = st.action_tx.send(action);
                    (st.wake_ui)();
                });
                return LRESULT(0);
            }
            if vk == 0x41 && ctrl && !alt && !shift {
                let _ = SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                return LRESULT(0);
            }
            if vk == 0x08 && ctrl && !alt && !shift {
                delete_prev_word_in_edit(hwnd);
                return LRESULT(0);
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEWHEEL => {
            let _ = SendMessageW(pop_hwnd, WM_MOUSEWHEEL, Some(wparam), Some(lparam));
            LRESULT(0)
        }
        WM_CHAR => {
            let ch = wparam.0 as u32;
            if ch == 0x09 || ch == 0x0D || ch == 0x0A || ch == 0x1B || ch == 0x01 || ch == 0x7F {
                return LRESULT(0);
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        WM_NCDESTROY => {
            let _ = RemoveWindowSubclass(hwnd, Some(palette_edit_subclass_proc), uid_subclass);
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        _ => DefSubclassProc(hwnd, msg, wparam, lparam),
    }
}

pub(super) unsafe extern "system" fn find_edit_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    uid_subclass: usize,
    dw_ref_data: usize,
) -> LRESULT {
    let find_hwnd = HWND(dw_ref_data as *mut _);
    match msg {
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let alt = GetKeyState(VK_MENU.0 as i32) < 0;
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            if vk == 0x0D {
                stop_find_debounce_timer(find_hwnd);
                let _ = with_state::<FindBarState, _>(find_hwnd, |st| {
                    st.debounce_pending = false;
                    let query = read_hwnd_text(hwnd);
                    let _ = st.action_tx.send(PopupAction::FindQuery {
                        query,
                        forward: !shift,
                        is_incremental: false,
                    });
                    (st.wake_ui)();
                });
                return LRESULT(0);
            }
            if vk == 0x1B {
                stop_find_debounce_timer(find_hwnd);
                let _ = with_state::<FindBarState, _>(find_hwnd, |st| {
                    st.debounce_pending = false;
                    let _ = st.action_tx.send(PopupAction::CloseFindBar);
                    (st.wake_ui)();
                });
                return LRESULT(0);
            }
            if vk == 0x41 && ctrl && !alt && !shift {
                let _ = SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                return LRESULT(0);
            }
            if vk == 0x08 && ctrl && !alt && !shift {
                delete_prev_word_in_edit(hwnd);
                return LRESULT(0);
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        WM_CHAR => {
            let ch = wparam.0 as u32;
            if ch == 0x0D || ch == 0x0A || ch == 0x1B || ch == 0x01 || ch == 0x7F {
                return LRESULT(0);
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        WM_NCDESTROY => {
            let _ = RemoveWindowSubclass(hwnd, Some(find_edit_subclass_proc), uid_subclass);
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        _ => DefSubclassProc(hwnd, msg, wparam, lparam),
    }
}

pub(super) fn read_hwnd_text(hwnd: HWND) -> String {
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len as usize) + 1];
    let copied = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if copied <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..copied as usize])
}

/// Synchronizes `PopupHost`'s in-memory `PopupKind` with live `EN_CHANGE` text from the native
/// child `EDIT` control so click hit-tests (`Kaydet`, `Klasör Ekle`, workspace rename) emit the
/// latest typed value immediately without waiting for a full redraw.
pub(super) fn sync_popover_edit_input(kind: &mut PopupKind, text: String) -> Option<PopupAction> {
    match kind {
        PopupKind::CommandPalette => Some(PopupAction::CommandPaletteQuery(text)),
        PopupKind::TabSearch { query } => {
            *query = text.clone();
            Some(PopupAction::TabSearchQuery(text))
        }
        PopupKind::BookmarkPopover(bm) => {
            if bm.creating_folder {
                bm.new_folder_name = text.clone();
            } else {
                bm.title = text.clone();
            }
            Some(PopupAction::BookmarkEditInput(text))
        }
        PopupKind::WorkspaceContextMenu {
            renaming: true,
            name_draft,
            ..
        } => {
            *name_draft = text.clone();
            Some(PopupAction::WorkspaceRenameInput(text))
        }
        PopupKind::TabGroupContextMenu {
            renaming: true,
            name_draft,
            ..
        } => {
            *name_draft = text.clone();
            Some(PopupAction::TabGroupRenameInput(text))
        }
        _ => None,
    }
}

pub(super) fn color_to_colorref(c: Color) -> COLORREF {
    COLORREF((c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16))
}
