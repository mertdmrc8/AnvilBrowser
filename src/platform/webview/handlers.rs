use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::sync::{Arc, RwLock};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2ContextMenuItem, ICoreWebView2Controller,
    ICoreWebView2Environment, ICoreWebView2Environment9, ICoreWebView2_11, ICoreWebView2_12,
    ICoreWebView2_14, ICoreWebView2_15, ICoreWebView2_2, ICoreWebView2_4, ICoreWebView2_8,
    COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND, COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR,
    COREWEBVIEW2_DOWNLOAD_STATE, COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED,
    COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED, COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG,
    COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
    COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN, COREWEBVIEW2_PERMISSION_KIND,
    COREWEBVIEW2_PERMISSION_STATE_ALLOW, COREWEBVIEW2_PERMISSION_STATE_DENY,
    COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_WEB_ERROR_STATUS,
};
use webview2_com::{
    take_pwstr, AcceleratorKeyPressedEventHandler, BytesReceivedChangedEventHandler,
    ContainsFullScreenElementChangedEventHandler, ContextMenuRequestedEventHandler,
    CreateCoreWebView2ControllerCompletedHandler, CustomItemSelectedEventHandler,
    DOMContentLoadedEventHandler, DocumentTitleChangedEventHandler, DownloadStartingEventHandler,
    FaviconChangedEventHandler, FocusChangedEventHandler, GetFaviconCompletedHandler,
    IsDocumentPlayingAudioChangedEventHandler, NavigationCompletedEventHandler,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler,
    PermissionRequestedEventHandler, ProcessFailedEventHandler,
    ServerCertificateErrorDetectedEventHandler, SourceChangedEventHandler,
    StateChangedEventHandler, StatusBarTextChangedEventHandler, WebMessageReceivedEventHandler,
    WindowCloseRequestedEventHandler,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_LCONTROL, VK_MENU, VK_RMENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    IsWindow, SetWindowTextW,
};
use windows_core::{w, BOOL, HSTRING, Interface, PWSTR};

use crate::session::TabId;

use super::helpers::{
    deduplicate_download_path_with_reserved, format_popup_title, is_allowed_external_protocol,
    is_allowed_home_message_source, is_certificate_error_status, is_navigate_to_string_data_url,
    is_oauth_or_popup_request_ex, is_safe_popup_or_tab_uri, is_valid_context_menu_link_uri,
    normalize_context_menu_selection, normalize_permission_origin,
    parse_verified_password_capture_message, parse_verified_reader_closed_message,
    sanitize_download_filename, unwrap_verified_home_message, update_home_flag_on_nav_starting,
};

const MAX_FAVICON_BYTES: usize = 1024 * 1024;
const MAX_PW_CAPTURE_MESSAGE_BYTES: usize = 8 * 1024;
use super::{SecretString, WebViewContextMenuAction, WebViewEvent};

use super::host::*;
use super::popups::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn wire_tab_handlers(
    tab_id: TabId,
    parent_hwnd: isize,
    env: &ICoreWebView2Environment,
    is_private: bool,
    controller: &ICoreWebView2Controller,
    webview: &ICoreWebView2,
    adblock_ctx: &SharedAdblockContext,
    download_dir: &Arc<RwLock<Option<PathBuf>>>,
    active_downloads: &SharedDownloads,
    site_permissions: &SharedPermissions,
    pending_permissions: &SharedPendingPermissions,
    default_bg: &Rc<Cell<(u8, u8, u8, u8)>>,
    autofill_state: &Rc<Cell<(bool, bool)>>,
    event_tx: &Sender<WebViewEvent>,
    wake_ui: &Arc<dyn Fn() + Send + Sync>,
    internal_queue: &SharedQueue,
    pending_popups: &SharedPendingPopups,
    cancelled_popups: &SharedCancelledPopups,
    next_popup_id: &Rc<Cell<u64>>,
    next_download_id: &Rc<Cell<u64>>,
    next_permission_id: &Rc<Cell<u64>>,
    pending_scroll_restore: Rc<Cell<Option<f64>>>,
    is_home_page: Rc<Cell<bool>>,
    pending_home_loads: Rc<Cell<u32>>,
    home_bridge_nonce: Rc<RefCell<Option<String>>>,
    cached_source_url: Rc<RefCell<String>>,
    search_engine_label: &Rc<RefCell<String>>,
    pw_capture_nonce: &Rc<String>,
) -> TabTokens {
    let mut accelerator_token = 0i64;
    {
        let tx = event_tx.clone();
        let wake = Arc::clone(wake_ui);
        let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND(0);
            if unsafe { args.KeyEventKind(&mut kind) }.is_err() {
                return Ok(());
            }
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
            {
                return Ok(());
            }
            let mut vk_raw = 0u32;
            if unsafe { args.VirtualKey(&mut vk_raw) }.is_err() {
                return Ok(());
            }
            let vk = vk_raw as u16;
            let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
            let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
            let alt = unsafe { GetKeyState(VK_MENU.0 as i32) } < 0;
            let alt_gr = unsafe { GetKeyState(VK_RMENU.0 as i32) } < 0
                && unsafe { GetKeyState(VK_LCONTROL.0 as i32) } < 0;
            if alt_gr
                || (ctrl
                    && alt
                    && !shift
                    && crate::platform::window::ctrl_alt_produces_char(vk_raw))
            {
                return Ok(());
            }
            let mapped_char = if ctrl && !alt {
                crate::platform::window::map_vk_to_char_with_shift(vk_raw, shift)
            } else {
                None
            };
            if let Some(action) = crate::platform::window::shortcut_to_action_with_char(
                vk,
                ctrl,
                shift,
                alt,
                alt_gr,
                mapped_char,
            ) {
                if crate::platform::window::should_intercept_webview_accelerator(action) {
                    unsafe {
                        let _ = args.SetHandled(true);
                    }
                    let _ = tx.send(WebViewEvent::AcceleratorKey {
                        vk,
                        ctrl,
                        shift,
                        alt,
                        alt_gr,
                        mapped_char,
                    });
                    wake();
                }
            }
            Ok(())
        }));
        unsafe {
            let _ = controller.add_AcceleratorKeyPressed(&handler, &mut accelerator_token);
        }
    }

    let mut got_focus_token = 0i64;
    {
        let tx = event_tx.clone();
        let wake = Arc::clone(wake_ui);
        let handler = FocusChangedEventHandler::create(Box::new(move |_, _| {
            let _ = tx.send(WebViewEvent::TabFocused(tab_id));
            wake();
            Ok(())
        }));
        unsafe {
            let _ = controller.add_GotFocus(&handler, &mut got_focus_token);
        }
    }

    let pending_main_nav: PendingMainNav = Rc::new(RefCell::new(None));
    let last_injected_url: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let cert_error_seen = Rc::new(Cell::new(false));

    let mut nav_starting_token = 0i64;
    {
        let pending_nav = Rc::clone(&pending_main_nav);
        let cached_src_nav = Rc::clone(&cached_source_url);
        let last_inj_nav = Rc::clone(&last_injected_url);
        let is_home_for_nav = Rc::clone(&is_home_page);
        let pending_home_for_nav = Rc::clone(&pending_home_loads);
        let nonce_for_nav = Rc::clone(&home_bridge_nonce);
        let cert_err_nav = Rc::clone(&cert_error_seen);
        let tx_nav = event_tx.clone();
        let wake_nav = Arc::clone(wake_ui);
        let handler = NavigationStartingEventHandler::create(Box::new(move |_, args| {
            if let Some(args) = args {
                let mut uri_raw = PWSTR::null();
                if unsafe { args.Uri(&mut uri_raw) }.is_ok() {
                    let uri = take_pwstr(uri_raw);
                    if is_allowed_external_protocol(&uri) {
                        let mut initiated = BOOL::default();
                        let user_initiated = unsafe { args.IsUserInitiated(&mut initiated) }
                            .is_ok()
                            && initiated.as_bool();
                        unsafe {
                            let _ = args.SetCancel(true);
                        }
                        if user_initiated {
                            launch_external_protocol(&uri);
                        }
                        return Ok(());
                    }
                    let (next_is_home, next_pending) = update_home_flag_on_nav_starting(
                        &uri,
                        is_home_for_nav.get(),
                        pending_home_for_nav.get(),
                    );
                    is_home_for_nav.set(next_is_home);
                    pending_home_for_nav.set(next_pending);
                    if next_is_home {
                        *cached_src_nav.borrow_mut() = String::new();
                    } else {
                        *nonce_for_nav.borrow_mut() = None;
                    }
                    *pending_nav.borrow_mut() = Some(uri);
                } else {
                    is_home_for_nav.set(false);
                    pending_home_for_nav.set(0);
                    *nonce_for_nav.borrow_mut() = None;
                }
                *last_inj_nav.borrow_mut() = None;
                cert_err_nav.set(false);
                let _ = tx_nav.send(WebViewEvent::LoadingChanged(tab_id, true));
                wake_nav();
            }
            Ok(())
        }));
        unsafe {
            let _ = webview.add_NavigationStarting(&handler, &mut nav_starting_token);
        }
    }
    let mut title_token = 0i64;
    {
        let tx = event_tx.clone();
        let wake = Arc::clone(wake_ui);
        let handler = DocumentTitleChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(wv) = sender {
                let title = read_webview_title(&wv);
                let _ = tx.send(WebViewEvent::TitleChanged(tab_id, title));
                wake();
            }
            Ok(())
        }));
        unsafe {
            let _ = webview.add_DocumentTitleChanged(&handler, &mut title_token);
        }
    }

    let mut source_token = 0i64;
    {
        let tx = event_tx.clone();
        let wake = Arc::clone(wake_ui);
        let is_home_for_src = Rc::clone(&is_home_page);
        let cached_src_changed = Rc::clone(&cached_source_url);
        let handler = SourceChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(wv) = sender {
                let url = read_webview_source(&wv);
                if is_home_for_src.get() && is_navigate_to_string_data_url(&url) {
                    return Ok(());
                }
                *cached_src_changed.borrow_mut() = url.clone();
                let _ = tx.send(WebViewEvent::UrlChanged(tab_id, url));
                wake();
            }
            Ok(())
        }));
        unsafe {
            let _ = webview.add_SourceChanged(&handler, &mut source_token);
        }
    }

    let dom_loaded_token = webview.cast::<ICoreWebView2_2>().ok().map(|wv2| {
        let ctx = adblock_ctx.clone();
        let cached_src_dom = Rc::clone(&cached_source_url);
        let is_home_dom = Rc::clone(&is_home_page);
        let last_inj_dom = Rc::clone(&last_injected_url);
        let mut token = 0i64;
        let handler = DOMContentLoadedEventHandler::create(Box::new(move |sender, _| {
            if is_home_dom.get() {
                return Ok(());
            }
            if let Some(wv) = sender {
                let cached = cached_src_dom.borrow().clone();
                let page_url = if cached.is_empty() {
                    read_webview_source(&wv)
                } else {
                    cached
                };
                if !page_url.is_empty()
                    && last_inj_dom.borrow().as_deref() != Some(page_url.as_str())
                {
                    inject_page_scripts(&wv, &page_url, &ctx);
                    *last_inj_dom.borrow_mut() = Some(page_url);
                }
            }
            Ok(())
        }));
        unsafe {
            let _ = wv2.add_DOMContentLoaded(&handler, &mut token);
        }
        token
    });

    let mut nav_completed_token = 0i64;
    {
        let tx = event_tx.clone();
        let wake = Arc::clone(wake_ui);
        let ctx = adblock_ctx.clone();
        let scroll_cell = Rc::clone(&pending_scroll_restore);
        let pending_nav = Rc::clone(&pending_main_nav);
        let cached_src_done = Rc::clone(&cached_source_url);
        let is_home_done = Rc::clone(&is_home_page);
        let last_inj_done = Rc::clone(&last_injected_url);
        let cert_err_done = Rc::clone(&cert_error_seen);
        let handler = NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
            *pending_nav.borrow_mut() = None;
            let (nav_ok, error_status) = if let Some(a) = args {
                let mut ok = BOOL::default();
                let ok_val = unsafe { a.IsSuccess(&mut ok) }.is_ok() && ok.as_bool();
                let mut st = COREWEBVIEW2_WEB_ERROR_STATUS(0);
                let _ = unsafe { a.WebErrorStatus(&mut st) };
                (ok_val, st.0)
            } else {
                (false, 0)
            };
            if let Some(wv) = sender {
                let is_home = is_home_done.get();
                if nav_ok && !is_home {
                    let live_url = read_webview_source(&wv);
                    if !live_url.is_empty() && !is_navigate_to_string_data_url(&live_url) {
                        *cached_src_done.borrow_mut() = live_url;
                    }
                }
                let page_url = if is_home {
                    String::new()
                } else {
                    let cached = cached_src_done.borrow().clone();
                    if cached.is_empty() {
                        read_webview_source(&wv)
                    } else {
                        cached
                    }
                };
                if !is_home
                    && !page_url.is_empty()
                    && last_inj_done.borrow().as_deref() != Some(page_url.as_str())
                {
                    inject_page_scripts(&wv, &page_url, &ctx);
                    *last_inj_done.borrow_mut() = Some(page_url.clone());
                }
                if let Some(y) = scroll_cell.take() {
                    if nav_ok && y.is_finite() && y > 0.0 {
                        let js = HSTRING::from(format!("window.scrollTo(0, {y});"));
                        unsafe {
                            let _ = wv.ExecuteScript(&js, None);
                        }
                    }
                }
                let _ = tx.send(WebViewEvent::LoadingChanged(tab_id, false));
                let _ = tx.send(WebViewEvent::NavigationCompleted {
                    tab_id,
                    ok: nav_ok,
                    error_status,
                });
                if !is_home {
                    if !nav_ok && is_certificate_error_status(error_status) {
                        cert_err_done.set(true);
                        let _ = tx.send(WebViewEvent::SecurityStateChanged {
                            tab_id,
                            tls_valid: false,
                        });
                    } else if nav_ok
                        && !cert_err_done.get()
                        && page_url
                            .get(..8)
                            .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
                    {
                        let _ = tx.send(WebViewEvent::SecurityStateChanged {
                            tab_id,
                            tls_valid: true,
                        });
                    }
                }
                wake();
            }
            Ok(())
        }));
        unsafe {
            let _ = webview.add_NavigationCompleted(&handler, &mut nav_completed_token);
        }
    }

    let mut process_failed_token = 0i64;
    {
        let tx = event_tx.clone();
        let wake = Arc::clone(wake_ui);
        let weak_q_pf = Rc::downgrade(internal_queue);
        let handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND(0);
            if let Some(a) = args {
                let _ = unsafe { a.ProcessFailedKind(&mut kind) };
            }
            let (reason, is_browser_exit, show_crash_page) = map_process_failed_kind(kind);
            if is_browser_exit {
                let _ = push_internal(&weak_q_pf, &wake, InternalMsg::BrowserProcessExited);
            }
            if show_crash_page {
                let _ = tx.send(WebViewEvent::LoadingChanged(tab_id, false));
                let _ = tx.send(WebViewEvent::ProcessCrashed {
                    tab_id,
                    kind: reason.to_string(),
                });
                wake();
            } else if reason == "unresponsive" {
                let _ = tx.send(WebViewEvent::TabUnresponsive(tab_id));
                wake();
            }
            Ok(())
        }));
        unsafe {
            let _ = webview.add_ProcessFailed(&handler, &mut process_failed_token);
        }
    }

    let permission_token = attach_permission_handler(
        webview,
        tab_id,
        site_permissions,
        pending_permissions,
        next_permission_id,
        event_tx,
        wake_ui,
    );

    let status_bar_token = webview.cast::<ICoreWebView2_12>().ok().map(|wv12| {
        let tx = event_tx.clone();
        let wake = Arc::clone(wake_ui);
        let mut token = 0i64;
        let handler = StatusBarTextChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(wv) = sender {
                if let Ok(inner12) = wv.cast::<ICoreWebView2_12>() {
                    let mut raw = PWSTR::null();
                    let text = if unsafe { inner12.StatusBarText(&mut raw) }.is_ok() {
                        take_pwstr(raw)
                    } else {
                        String::new()
                    };
                    let _ = tx.send(WebViewEvent::StatusTextChanged(tab_id, text));
                    wake();
                }
            }
            Ok(())
        }));
        unsafe {
            let _ = wv12.add_StatusBarTextChanged(&handler, &mut token);
        }
        token
    });

    let cert_error_token = webview.cast::<ICoreWebView2_14>().ok().map(|wv14| {
        let tx = event_tx.clone();
        let wake = Arc::clone(wake_ui);
        let cert_err_cb = Rc::clone(&cert_error_seen);
        let mut token = 0i64;
        let handler = ServerCertificateErrorDetectedEventHandler::create(Box::new(
            move |_, _| {
                // Do NOT bypass invalid TLS certificates; only report unsafe state to UI.
                cert_err_cb.set(true);
                let _ = tx.send(WebViewEvent::SecurityStateChanged {
                    tab_id,
                    tls_valid: false,
                });
                wake();
                Ok(())
            },
        ));
        unsafe {
            let _ = wv14.add_ServerCertificateErrorDetected(&handler, &mut token);
        }
        token
    });

    let mut fullscreen_token = 0i64;
    {
        let tx = event_tx.clone();
        let wake = Arc::clone(wake_ui);
        let handler =
            ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    let mut is_fs = BOOL::default();
                    if unsafe { wv.ContainsFullScreenElement(&mut is_fs) }.is_ok() {
                        let _ = tx.send(WebViewEvent::FullscreenChanged(tab_id, is_fs.as_bool()));
                        wake();
                    }
                }
                Ok(())
            }));
        unsafe {
            let _ = webview.add_ContainsFullScreenElementChanged(&handler, &mut fullscreen_token);
        }
    }

    let audio_token = webview.cast::<ICoreWebView2_8>().ok().map(|wv8| {
        let tx = event_tx.clone();
        let wake = Arc::clone(wake_ui);
        let mut token = 0i64;
        let handler =
            IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    if let Ok(wv8_inner) = wv.cast::<ICoreWebView2_8>() {
                        let mut playing = BOOL::default();
                        if unsafe { wv8_inner.IsDocumentPlayingAudio(&mut playing) }.is_ok() {
                            let _ = tx.send(WebViewEvent::AudioStateChanged(
                                tab_id,
                                playing.as_bool(),
                            ));
                            wake();
                        }
                    }
                }
                Ok(())
            }));
        unsafe {
            let _ = wv8.add_IsDocumentPlayingAudioChanged(&handler, &mut token);
        }
        token
    });

    let download_token = attach_download_handler(
        webview,
        tab_id,
        download_dir,
        active_downloads,
        next_download_id,
        event_tx,
        wake_ui,
    );

    let web_resource_token = attach_adblock_handler(
        webview,
        env,
        adblock_ctx,
        Some(tab_id),
        Some(pending_main_nav),
        Some(Rc::clone(&cached_source_url)),
        event_tx,
        wake_ui,
    );

    let mut web_message_token = 0i64;
    {
        let tx = event_tx.clone();
        let wake = Arc::clone(wake_ui);
        let is_home_for_msg = Rc::clone(&is_home_page);
        let nonce_for_msg = Rc::clone(&home_bridge_nonce);
        let cached_src_for_msg = Rc::clone(&cached_source_url);
        let pw_nonce_for_msg = Rc::clone(pw_capture_nonce);
        let handler = WebMessageReceivedEventHandler::create(Box::new(move |sender, args| {
            let Some(wv) = sender else {
                return Ok(());
            };
            let Some(args) = args else {
                return Ok(());
            };
            let mut arg_source_raw = PWSTR::null();
            if unsafe { args.Source(&mut arg_source_raw) }.is_err() {
                return Ok(());
            }
            let arg_source = take_pwstr(arg_source_raw);
            let wv_source = read_webview_source(&wv);

            if is_home_for_msg.get() {
                // Security guard: accept internal-page WebMessage ONLY from NavigateToString
                // pages armed by navigate_to_html AND carrying the matching per-tab random nonce.
                if !is_allowed_home_message_source(true, &wv_source)
                    || !is_allowed_home_message_source(true, &arg_source)
                {
                    return Ok(());
                }
                let max_envelope_bytes = MAX_WEB_MESSAGE_BYTES * 6 + 256;
                let mut msg_raw = PWSTR::null();
                if unsafe { args.TryGetWebMessageAsString(&mut msg_raw) }.is_ok() {
                    let raw_json = take_pwstr(msg_raw);
                    if raw_json.is_empty() || raw_json.len() > max_envelope_bytes {
                        return Ok(());
                    }
                    let payload = {
                        let expected = nonce_for_msg.borrow();
                        unwrap_verified_home_message(&raw_json, expected.as_deref())
                    };
                    let Some(payload) = payload else {
                        return Ok(());
                    };
                    if !payload.is_empty() && payload.len() <= MAX_WEB_MESSAGE_BYTES {
                        let _ = tx.send(WebViewEvent::WebMessage(tab_id, payload));
                        wake();
                    }
                }
                return Ok(());
            }

            // Non-home web pages: read structured-cloned JS object via `WebMessageAsJson`
            // (never `TryGetWebMessageAsString`, which returns E_INVALIDARG for JS objects).
            // Accept ONLY nonce-verified Reader Mode close notices (all windows) and
            // nonce-verified HTTPS password captures (non-private windows only).
            let top_url = if !wv_source.is_empty() {
                wv_source
            } else {
                cached_src_for_msg.borrow().clone()
            };
            let mut msg_raw = PWSTR::null();
            if unsafe { args.WebMessageAsJson(&mut msg_raw) }.is_ok() {
                let mut raw_json = take_pwstr(msg_raw);
                let mut reader_closed = false;
                let mut parsed_capture = None;
                if !raw_json.is_empty() && raw_json.len() <= MAX_PW_CAPTURE_MESSAGE_BYTES {
                    if parse_verified_reader_closed_message(
                        &raw_json,
                        pw_nonce_for_msg.as_str(),
                        &top_url,
                        &arg_source,
                    ) {
                        reader_closed = true;
                    } else if !is_private {
                        parsed_capture = parse_verified_password_capture_message(
                            &raw_json,
                            pw_nonce_for_msg.as_str(),
                            &top_url,
                            &arg_source,
                        );
                    }
                }
                // SAFETY: Overwriting bytes with ASCII 0x00 preserves UTF-8 validity before clearing.
                unsafe {
                    crate::passwords::zeroize_bytes(raw_json.as_bytes_mut());
                }
                raw_json.clear();

                if reader_closed {
                    let _ = tx.send(WebViewEvent::ReaderModeClosed(tab_id));
                    wake();
                } else if let Some(cap) = parsed_capture {
                    let _ = tx.send(WebViewEvent::PasswordCaptureCandidate {
                        tab_id,
                        origin: cap.origin,
                        url: cap.url,
                        username: cap.username,
                        password: SecretString::new(cap.password),
                    });
                    wake();
                }
            }
            Ok(())
        }));
        unsafe {
            let _ = webview.add_WebMessageReceived(&handler, &mut web_message_token);
        }
    }

    let context_menu_token = webview.cast::<ICoreWebView2_11>().ok().and_then(|wv11| {
        let env9 = env.cast::<ICoreWebView2Environment9>().ok()?;
        let is_home_ctx = Rc::clone(&is_home_page);
        let engine_label_ctx = Rc::clone(search_engine_label);
        let tx_ctx = event_tx.clone();
        let wake_ctx = Arc::clone(wake_ui);
        let mut token = 0i64;
        let handler = ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
            if is_home_ctx.get() {
                return Ok(());
            }
            let Some(args) = args else {
                return Ok(());
            };
            let Ok(target) = (unsafe { args.ContextMenuTarget() }) else {
                return Ok(());
            };
            let Ok(items) = (unsafe { args.MenuItems() }) else {
                return Ok(());
            };

            let mut has_link = BOOL::default();
            let link_uri =
                if unsafe { target.HasLinkUri(&mut has_link) }.is_ok() && has_link.as_bool() {
                    let mut raw = PWSTR::null();
                    if unsafe { target.LinkUri(&mut raw) }.is_ok() {
                        let u = take_pwstr(raw);
                        is_valid_context_menu_link_uri(&u).then_some(u)
                    } else {
                        None
                    }
                } else {
                    None
                };

            let mut has_sel = BOOL::default();
            let selection =
                if unsafe { target.HasSelection(&mut has_sel) }.is_ok() && has_sel.as_bool() {
                    let mut raw = PWSTR::null();
                    if unsafe { target.SelectionText(&mut raw) }.is_ok() {
                        normalize_context_menu_selection(&take_pwstr(raw))
                    } else {
                        None
                    }
                } else {
                    None
                };

            if link_uri.is_none() && selection.is_none() {
                return Ok(());
            }

            // Remove Edge's redundant built-in "searchWeb" item when showing Anvil's engine search.
            if selection.is_some() {
                let mut existing_count = 0u32;
                if unsafe { items.Count(&mut existing_count) }.is_ok() {
                    for idx in (0..existing_count).rev() {
                        if let Ok(item) = unsafe { items.GetValueAtIndex(idx) } {
                            let mut name_raw = PWSTR::null();
                            if unsafe { item.Name(&mut name_raw) }.is_ok()
                                && take_pwstr(name_raw).eq_ignore_ascii_case("searchWeb")
                            {
                                unsafe {
                                    let _ = items.RemoveValueAtIndex(idx);
                                }
                            }
                        }
                    }
                }
            }

            let make_cmd_item =
                |label: &str,
                 action: WebViewContextMenuAction|
                 -> Option<ICoreWebView2ContextMenuItem> {
                    let label_w = HSTRING::from(label);
                    let item = unsafe {
                        env9.CreateContextMenuItem(
                            &label_w,
                            None,
                            COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND,
                        )
                    }
                    .ok()?;
                    let tx_item = tx_ctx.clone();
                    let wake_item = Arc::clone(&wake_ctx);
                    let sel_handler = CustomItemSelectedEventHandler::create(Box::new(
                        move |_, _| {
                            let _ = tx_item.send(WebViewEvent::ContextMenuAction {
                                tab_id,
                                action: action.clone(),
                            });
                            wake_item();
                            Ok(())
                        },
                    ));
                    let mut sel_tok = 0i64;
                    if unsafe { item.add_CustomItemSelected(&sel_handler, &mut sel_tok) }.is_err() {
                        return None;
                    }
                    Some(item)
                };

            let mut insert_idx = 0u32;
            if let Some(uri) = link_uri {
                let link_entries = [
                    (
                        "Bölünmüş Görünümde Aç",
                        WebViewContextMenuAction::OpenInSplit(uri.clone()),
                    ),
                    (
                        "Arka Planda Yeni Sekmede Aç",
                        WebViewContextMenuAction::OpenInBackgroundTab(uri.clone()),
                    ),
                    (
                        "Gizli Pencerede Aç",
                        WebViewContextMenuAction::OpenInPrivate(uri.clone()),
                    ),
                    (
                        "Temiz Bağlantıyı Kopyala",
                        WebViewContextMenuAction::CopyCleanLink(uri),
                    ),
                ];
                for (label, action) in link_entries {
                    if let Some(item) = make_cmd_item(label, action) {
                        if unsafe { items.InsertValueAtIndex(insert_idx, &item) }.is_ok() {
                            insert_idx += 1;
                        }
                    }
                }
            }

            if let Some(sel) = selection {
                let engine_name = engine_label_ctx.borrow().clone();
                let search_label = format!("{engine_name} ile Ara");
                if let Some(item) = make_cmd_item(
                    &search_label,
                    WebViewContextMenuAction::SearchSelection(sel),
                ) {
                    if unsafe { items.InsertValueAtIndex(insert_idx, &item) }.is_ok() {
                        insert_idx += 1;
                    }
                }
            }

            if insert_idx > 0 {
                let mut total_count = 0u32;
                if unsafe { items.Count(&mut total_count) }.is_ok() && total_count > insert_idx {
                    if let Ok(sep) = unsafe {
                        env9.CreateContextMenuItem(
                            w!(""),
                            None,
                            COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR,
                        )
                    } {
                        unsafe {
                            let _ = items.InsertValueAtIndex(insert_idx, &sep);
                        }
                    }
                }
            }

            Ok(())
        }));
        unsafe { wv11.add_ContextMenuRequested(&handler, &mut token) }
            .is_ok()
            .then_some(token)
    });

    let favicon_changed_token = webview.cast::<ICoreWebView2_15>().ok().map(|wv15| {
        let tx = event_tx.clone();
        let wake = Arc::clone(wake_ui);
        let mut token = 0i64;
        let handler = FaviconChangedEventHandler::create(Box::new(move |sender, _| {
            let Some(wv) = sender else {
                return Ok(());
            };
            let Ok(wv15_inner) = wv.cast::<ICoreWebView2_15>() else {
                return Ok(());
            };
            let source_url = read_webview_source(&wv);
            let tx_done = tx.clone();
            let wake_done = Arc::clone(&wake);
            let get_handler = GetFaviconCompletedHandler::create(Box::new(move |hr, stream| {
                if hr.is_ok() {
                    if let Some(stream) = stream {
                        if let Ok(bytes) = read_istream_bytes_capped(&stream, MAX_FAVICON_BYTES)
                        {
                            if !bytes.is_empty() {
                                let _ = tx_done.send(WebViewEvent::FaviconCaptured {
                                    tab_id,
                                    source_url: source_url.clone(),
                                    png_bytes: bytes,
                                });
                                wake_done();
                            }
                        }
                    }
                }
                Ok(())
            }));
            unsafe {
                let _ = wv15_inner
                    .GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &get_handler);
            }
            Ok(())
        }));
        unsafe {
            let _ = wv15.add_FaviconChanged(&handler, &mut token);
        }
        token
    });

    let mut window_close_token = 0i64;
    {
        let tx = event_tx.clone();
        let wake = Arc::clone(wake_ui);
        let handler = WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
            let _ = tx.send(WebViewEvent::CloseTabRequested(tab_id));
            wake();
            Ok(())
        }));
        unsafe {
            let _ = webview.add_WindowCloseRequested(&handler, &mut window_close_token);
        }
    }

    let mut new_window_token = 0i64;
    {
        let env_popup = env.clone();
        let ctx_popup = adblock_ctx.clone();
        let dl_dir_popup = Arc::clone(download_dir);
        let active_dl_popup = Rc::clone(active_downloads);
        let dl_counter_popup = Rc::clone(next_download_id);
        let perms_popup = Arc::clone(site_permissions);
        let pending_perms_popup = Rc::clone(pending_permissions);
        let perm_counter_popup = Rc::clone(next_permission_id);
        let default_bg_popup = Rc::clone(default_bg);
        let autofill_popup = Rc::clone(autofill_state);
        let tx = event_tx.clone();
        let wake = Arc::clone(wake_ui);
        let weak_q = Rc::downgrade(internal_queue);
        let weak_pending = Rc::downgrade(pending_popups);
        let weak_cancelled = Rc::downgrade(cancelled_popups);
        let popup_counter = Rc::clone(next_popup_id);
        let handler = NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut uri_raw = PWSTR::null();
            let uri = if unsafe { args.Uri(&mut uri_raw) }.is_ok() {
                take_pwstr(uri_raw)
            } else {
                String::new()
            };

            let mut initiated = BOOL::default();
            let user_initiated =
                unsafe { args.IsUserInitiated(&mut initiated) }.is_ok() && initiated.as_bool();

            if is_allowed_external_protocol(&uri) {
                unsafe {
                    let _ = args.SetHandled(true);
                }
                if user_initiated {
                    launch_external_protocol(&uri);
                }
                return Ok(());
            }

            let features = read_window_features(&args);
            if !is_oauth_or_popup_request_ex(&uri, features.has_features, user_initiated) {
                unsafe {
                    let _ = args.SetHandled(true);
                }
                if is_safe_popup_or_tab_uri(&uri) {
                    let _ = tx.send(WebViewEvent::OpenNewTab(uri));
                    wake();
                }
                return Ok(());
            }

            let Ok(deferral) = (unsafe { args.GetDeferral() }) else {
                unsafe {
                    let _ = args.SetHandled(true);
                }
                if is_safe_popup_or_tab_uri(&uri) {
                    let _ = tx.send(WebViewEvent::OpenNewTab(uri));
                    wake();
                }
                return Ok(());
            };

            let popup_id = popup_counter.get();
            popup_counter.set(popup_id.wrapping_add(1).max(1));

            let Ok(popup_hwnd) =
                create_oauth_popup_window(parent_hwnd, popup_id, features, &weak_q, &wake)
            else {
                // Fail-closed: never allow WebView2 to spawn an unprotected Edge popup.
                unsafe {
                    let _ = args.SetHandled(true);
                    let _ = deferral.Complete();
                }
                return Ok(());
            };

            if let Some(pending) = weak_pending.upgrade() {
                pending.borrow_mut().insert(popup_id, popup_hwnd.0 as isize);
            }

            let env_for_adblock = env_popup.clone();
            let ctx_for_adblock = ctx_popup.clone();
            let dl_dir_cb = Arc::clone(&dl_dir_popup);
            let active_dl_cb = Rc::clone(&active_dl_popup);
            let dl_counter_cb = Rc::clone(&dl_counter_popup);
            let perms_cb = Arc::clone(&perms_popup);
            let pending_perms_cb = Rc::clone(&pending_perms_popup);
            let perm_counter_cb = Rc::clone(&perm_counter_popup);
            let bg_for_popup = default_bg_popup.get();
            let (pw_auto_popup, gen_auto_popup) = autofill_popup.get();
            let initial_uri = uri;
            let tx_popup = tx.clone();
            let wake_popup = Arc::clone(&wake);
            let weak_q_popup = weak_q.clone();
            let weak_pending_cb = weak_pending.clone();
            let weak_cancelled_cb = weak_cancelled.clone();
            let args_cb = args.clone();
            let deferral_cb = deferral.clone();

            let ctrl_handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                move |hr, controller| {
                    let manager_alive = weak_q_popup.upgrade().is_some();
                    let is_cancelled = weak_cancelled_cb
                        .upgrade()
                        .is_some_and(|c| c.borrow_mut().remove(&popup_id));
                    let window_alive = unsafe { IsWindow(Some(popup_hwnd)) }.as_bool();

                    if !manager_alive || is_cancelled || !window_alive {
                        if let Some(pending) = weak_pending_cb.upgrade() {
                            pending.borrow_mut().remove(&popup_id);
                        }
                        if let Some(ctrl) = controller {
                            unsafe {
                                let _ = ctrl.Close();
                            }
                        }
                        destroy_window_if_valid(popup_hwnd);
                        // Fail-closed: never fall back to unmanaged Edge popup.
                        unsafe {
                            let _ = args_cb.SetHandled(true);
                            let _ = deferral_cb.Complete();
                        }
                        return Ok(());
                    }

                    let setup_ok = if hr.is_ok() {
                        if let Some(ctrl) = controller {
                            apply_default_background_color(&ctrl, bg_for_popup);
                            resize_popup_controller(popup_hwnd, &ctrl);
                            unsafe {
                                let _ = ctrl.SetIsVisible(true);
                            }
                            if let Ok(popup_wv) = unsafe { ctrl.CoreWebView2() } {
                                apply_autofill_to_webview(
                                    &popup_wv,
                                    pw_auto_popup,
                                    gen_auto_popup,
                                );
                                let init_title = format_popup_title("", &initial_uri);
                                let init_title_w = HSTRING::from(init_title);
                                unsafe {
                                    let _ = SetWindowTextW(popup_hwnd, &init_title_w);
                                }
                                let popup_cached_src: Rc<RefCell<String>> =
                                    Rc::new(RefCell::new(initial_uri.clone()));
                                let mut src_tok = 0i64;
                                let popup_src_for_changed = Rc::clone(&popup_cached_src);
                                let src_handler = SourceChangedEventHandler::create(Box::new(
                                    move |sender, _| {
                                        if let Some(wv) = sender {
                                            let url = read_webview_source(&wv);
                                            *popup_src_for_changed.borrow_mut() = url.clone();
                                            let title = read_webview_title(&wv);
                                            let caption =
                                                HSTRING::from(format_popup_title(&title, &url));
                                            unsafe {
                                                let _ = SetWindowTextW(popup_hwnd, &caption);
                                            }
                                        }
                                        Ok(())
                                    },
                                ));
                                unsafe {
                                    let _ = popup_wv
                                        .add_SourceChanged(&src_handler, &mut src_tok);
                                }
                                let mut title_tok = 0i64;
                                let title_handler = DocumentTitleChangedEventHandler::create(
                                    Box::new(move |sender, _| {
                                        if let Some(wv) = sender {
                                            let url = read_webview_source(&wv);
                                            let title = read_webview_title(&wv);
                                            let caption =
                                                HSTRING::from(format_popup_title(&title, &url));
                                            unsafe {
                                                let _ = SetWindowTextW(popup_hwnd, &caption);
                                            }
                                        }
                                        Ok(())
                                    }),
                                );
                                unsafe {
                                    let _ = popup_wv.add_DocumentTitleChanged(
                                        &title_handler,
                                        &mut title_tok,
                                    );
                                }
                                let wr_tok = attach_adblock_handler(
                                    &popup_wv,
                                    &env_for_adblock,
                                    &ctx_for_adblock,
                                    None,
                                    None,
                                    Some(Rc::clone(&popup_cached_src)),
                                    &tx_popup,
                                    &wake_popup,
                                );
                                let perm_tok = attach_permission_handler(
                                    &popup_wv,
                                    tab_id,
                                    &perms_cb,
                                    &pending_perms_cb,
                                    &perm_counter_cb,
                                    &tx_popup,
                                    &wake_popup,
                                );
                                let dl_tok = attach_download_handler(
                                    &popup_wv,
                                    tab_id,
                                    &dl_dir_cb,
                                    &active_dl_cb,
                                    &dl_counter_cb,
                                    &tx_popup,
                                    &wake_popup,
                                );
                                let mut popup_nw_tok = 0i64;
                                {
                                    let tx_nw = tx_popup.clone();
                                    let wake_nw = Arc::clone(&wake_popup);
                                    let nw_handler = NewWindowRequestedEventHandler::create(
                                        Box::new(move |_, nw_args| {
                                            let Some(nw_args) = nw_args else {
                                                return Ok(());
                                            };
                                            let mut u_raw = PWSTR::null();
                                            let u = if unsafe { nw_args.Uri(&mut u_raw) }.is_ok() {
                                                take_pwstr(u_raw)
                                            } else {
                                                String::new()
                                            };
                                            let mut init_b = BOOL::default();
                                            let is_user = unsafe {
                                                nw_args.IsUserInitiated(&mut init_b)
                                            }
                                            .is_ok()
                                                && init_b.as_bool();
                                            // Always handled: route nested popups safely to main window tabs.
                                            unsafe {
                                                let _ = nw_args.SetHandled(true);
                                            }
                                            if is_allowed_external_protocol(&u) {
                                                if is_user {
                                                    launch_external_protocol(&u);
                                                }
                                            } else if is_safe_popup_or_tab_uri(&u) {
                                                let _ = tx_nw.send(WebViewEvent::OpenNewTab(u));
                                                wake_nw();
                                            }
                                            Ok(())
                                        }),
                                    );
                                    unsafe {
                                        let _ = popup_wv.add_NewWindowRequested(
                                            &nw_handler,
                                            &mut popup_nw_tok,
                                        );
                                    }
                                }
                                let mut nav_tok = 0i64;
                                let popup_nav_handler =
                                    NavigationStartingEventHandler::create(Box::new(
                                        move |_, nav_args| {
                                            if let Some(a) = nav_args {
                                                let mut u_raw = PWSTR::null();
                                                if unsafe { a.Uri(&mut u_raw) }.is_ok() {
                                                    let u = take_pwstr(u_raw);
                                                    if is_allowed_external_protocol(&u) {
                                                        let mut initiated = BOOL::default();
                                                        let ok = unsafe {
                                                            a.IsUserInitiated(&mut initiated)
                                                        }
                                                        .is_ok()
                                                            && initiated.as_bool();
                                                        unsafe {
                                                            let _ = a.SetCancel(true);
                                                        }
                                                        if ok {
                                                            launch_external_protocol(&u);
                                                        }
                                                    }
                                                }
                                            }
                                            Ok(())
                                        },
                                    ));
                                unsafe {
                                    let _ = popup_wv
                                        .add_NavigationStarting(&popup_nav_handler, &mut nav_tok);
                                }
                                let cert_tok = popup_wv.cast::<ICoreWebView2_14>().ok().and_then(
                                    |wv14| {
                                        let mut tok = 0i64;
                                        let cert_handler =
                                            ServerCertificateErrorDetectedEventHandler::create(
                                                Box::new(move |_, _| {
                                                    // Fail closed: do NOT bypass TLS errors in OAuth popups.
                                                    Ok(())
                                                }),
                                            );
                                        unsafe {
                                            wv14.add_ServerCertificateErrorDetected(
                                                &cert_handler,
                                                &mut tok,
                                            )
                                        }
                                        .is_ok()
                                        .then_some(tok)
                                    },
                                );
                                let weak_q_pf = weak_q_popup.clone();
                                let wake_pf = Arc::clone(&wake_popup);
                                let mut pf_tok = 0i64;
                                let pf_handler = ProcessFailedEventHandler::create(Box::new(
                                    move |_, pf_args| {
                                        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND(0);
                                        if let Some(a) = pf_args {
                                            let _ = unsafe { a.ProcessFailedKind(&mut kind) };
                                        }
                                        let (_, is_browser_exit, show_crash) =
                                            map_process_failed_kind(kind);
                                        if is_browser_exit {
                                            let _ = push_internal(
                                                &weak_q_pf,
                                                &wake_pf,
                                                InternalMsg::BrowserProcessExited,
                                            );
                                        } else if show_crash {
                                            let _ = push_internal(
                                                &weak_q_pf,
                                                &wake_pf,
                                                InternalMsg::ClosePopup(popup_id),
                                            );
                                        }
                                        Ok(())
                                    },
                                ));
                                unsafe {
                                    let _ = popup_wv.add_ProcessFailed(&pf_handler, &mut pf_tok);
                                }
                                let weak_q_close = weak_q_popup.clone();
                                let wake_close = Arc::clone(&wake_popup);
                                let mut close_tok = 0i64;
                                let close_handler =
                                    WindowCloseRequestedEventHandler::create(Box::new(
                                        move |_, _| {
                                            let _ = push_internal(
                                                &weak_q_close,
                                                &wake_close,
                                                InternalMsg::ClosePopup(popup_id),
                                            );
                                            Ok(())
                                        },
                                    ));
                                unsafe {
                                    let _ = popup_wv.add_WindowCloseRequested(
                                        &close_handler,
                                        &mut close_tok,
                                    );
                                    let _ = args_cb.SetNewWindow(&popup_wv);
                                    let _ = args_cb.SetHandled(true);
                                }
                                if let Some(dropped) = push_internal(
                                    &weak_q_popup,
                                    &wake_popup,
                                    InternalMsg::PopupReady {
                                        popup_id,
                                        hwnd: popup_hwnd,
                                        controller: ctrl,
                                        webview: popup_wv,
                                        close_token: close_tok,
                                        web_resource_token: wr_tok,
                                        source_token: src_tok,
                                        title_token: title_tok,
                                        nav_starting_token: nav_tok,
                                        cert_error_token: cert_tok,
                                        process_failed_token: pf_tok,
                                        permission_token: perm_tok,
                                        download_token: dl_tok,
                                        new_window_token: popup_nw_tok,
                                    },
                                ) {
                                    cleanup_dropped_msg(dropped);
                                }
                                true
                            } else {
                                unsafe {
                                    let _ = ctrl.Close();
                                }
                                false
                            }
                        } else {
                            false
                        }
                    } else {
                        false
                    };

                    if !setup_ok {
                        if let Some(pending) = weak_pending_cb.upgrade() {
                            pending.borrow_mut().remove(&popup_id);
                        }
                        // Fail-closed: never fall back to unmanaged Edge popup.
                        unsafe {
                            let _ = args_cb.SetHandled(true);
                        }
                        destroy_window_if_valid(popup_hwnd);
                    }
                    unsafe {
                        let _ = deferral_cb.Complete();
                    }
                    Ok(())
                },
            ));

            if create_controller_with_profile(&env_popup, is_private, popup_hwnd, &ctrl_handler)
                .is_err()
            {
                if let Some(pending) = weak_pending.upgrade() {
                    pending.borrow_mut().remove(&popup_id);
                }
                // Fail-closed: never fall back to unmanaged Edge popup.
                unsafe {
                    let _ = args.SetHandled(true);
                }
                destroy_window_if_valid(popup_hwnd);
                unsafe {
                    let _ = deferral.Complete();
                }
            }

            Ok(())
        }));
        unsafe {
            let _ = webview.add_NewWindowRequested(&handler, &mut new_window_token);
        }
    }

    TabTokens {
        accelerator: accelerator_token,
        got_focus: got_focus_token,
        title: title_token,
        source: source_token,
        nav_starting: nav_starting_token,
        nav_completed: nav_completed_token,
        fullscreen: fullscreen_token,
        new_window: new_window_token,
        window_close: window_close_token,
        web_resource: web_resource_token,
        web_message: web_message_token,
        process_failed: process_failed_token,
        permission: permission_token,
        status_bar: status_bar_token,
        cert_error: cert_error_token,
        dom_loaded: dom_loaded_token,
        download: download_token,
        audio: audio_token,
        favicon_changed: favicon_changed_token,
        context_menu: context_menu_token,
    }
}

fn attach_permission_handler(
    webview: &ICoreWebView2,
    tab_id: TabId,
    site_permissions: &SharedPermissions,
    pending_permissions: &SharedPendingPermissions,
    next_permission_id: &Rc<Cell<u64>>,
    event_tx: &Sender<WebViewEvent>,
    wake_ui: &Arc<dyn Fn() + Send + Sync>,
) -> i64 {
    let mut permission_token = 0i64;
    let tx = event_tx.clone();
    let wake = Arc::clone(wake_ui);
    let perms = Arc::clone(site_permissions);
    let pending_perms = Rc::clone(pending_permissions);
    let perm_counter = Rc::clone(next_permission_id);
    let handler = PermissionRequestedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else {
            return Ok(());
        };
        let mut uri_raw = PWSTR::null();
        let uri = if unsafe { args.Uri(&mut uri_raw) }.is_ok() {
            take_pwstr(uri_raw)
        } else {
            String::new()
        };
        let mut kind = COREWEBVIEW2_PERMISSION_KIND(0);
        if unsafe { args.PermissionKind(&mut kind) }.is_err() {
            return Ok(());
        }
        let Some(origin) = normalize_permission_origin(&uri) else {
            return Ok(());
        };
        let permission = map_permission_kind(kind);
        let decision = {
            let guard = perms.read().unwrap_or_else(|e| e.into_inner());
            guard
                .get(&(origin.clone(), permission.to_string()))
                .copied()
                .or_else(|| {
                    if permission == "clipboard_read" {
                        guard.get(&(origin.clone(), "clipboard".to_string())).copied()
                    } else {
                        None
                    }
                })
        };
        match decision {
            Some(true) => unsafe {
                let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW);
            },
            Some(false) => unsafe {
                let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
            },
            None => match unsafe { args.GetDeferral() } {
                Ok(deferral) => {
                    let request_id = perm_counter.get();
                    perm_counter.set(request_id.wrapping_add(1).max(1));
                    pending_perms.borrow_mut().insert(
                        request_id,
                        PendingPermissionEntry {
                            args,
                            deferral,
                            tab_id,
                            origin: origin.clone(),
                            permission: permission.to_string(),
                            created_at: std::time::Instant::now(),
                        },
                    );
                    let _ = tx.send(WebViewEvent::PermissionRequested {
                        request_id,
                        tab_id,
                        origin,
                        permission: permission.to_string(),
                    });
                    wake();
                }
                Err(_) => {
                    let _ = tx.send(WebViewEvent::PermissionSeen {
                        tab_id,
                        origin,
                        permission: permission.to_string(),
                    });
                    wake();
                }
            },
        }
        Ok(())
    }));
    unsafe {
        let _ = webview.add_PermissionRequested(&handler, &mut permission_token);
    }
    permission_token
}

fn attach_download_handler(
    webview: &ICoreWebView2,
    tab_id: TabId,
    download_dir: &Arc<RwLock<Option<PathBuf>>>,
    active_downloads: &SharedDownloads,
    next_download_id: &Rc<Cell<u64>>,
    event_tx: &Sender<WebViewEvent>,
    wake_ui: &Arc<dyn Fn() + Send + Sync>,
) -> Option<i64> {
    webview.cast::<ICoreWebView2_4>().ok().map(|wv4| {
        let tx = event_tx.clone();
        let wake = Arc::clone(wake_ui);
        let dl_counter = Rc::clone(next_download_id);
        let dl_dir = Arc::clone(download_dir);
        let downloads_map = Rc::clone(active_downloads);
        let mut token = 0i64;
        let handler = DownloadStartingEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let Ok(op) = (unsafe { args.DownloadOperation() }) else {
                return Ok(());
            };
            // Suppress Edge's duplicate download flyout.
            unsafe {
                let _ = args.SetHandled(true);
            }
            let download_id = dl_counter.get();
            dl_counter.set(download_id.wrapping_add(1).max(1));
            let mut uri_raw = PWSTR::null();
            let url = if unsafe { op.Uri(&mut uri_raw) }.is_ok() {
                take_pwstr(uri_raw)
            } else {
                String::new()
            };
            let mut path_raw = PWSTR::null();
            let mut dest_path = if unsafe { args.ResultFilePath(&mut path_raw) }.is_ok() {
                take_pwstr(path_raw)
            } else {
                String::new()
            };
            let filename =
                sanitize_download_filename(&extract_download_filename(&dest_path, &url));
            let custom_dir = dl_dir
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            let target_dir = custom_dir
                .filter(|d| d.is_dir())
                .or_else(|| Path::new(&dest_path).parent().map(Path::to_path_buf));
            if let Some(dir) = target_dir {
                let reserved: Vec<PathBuf> = downloads_map
                    .borrow()
                    .values()
                    .map(|e| e.dest_path.clone())
                    .collect();
                let target = deduplicate_download_path_with_reserved(&dir, &filename, &reserved);
                let target_w = HSTRING::from(target.as_os_str());
                if unsafe { args.SetResultFilePath(&target_w) }.is_ok() {
                    dest_path = target.to_string_lossy().to_string();
                }
            }
            let final_filename =
                sanitize_download_filename(&extract_download_filename(&dest_path, &url));
            let url_for_start = url.clone();
            let dest_path_for_start = dest_path.clone();
            let reserved_dest = PathBuf::from(&dest_path_for_start);

            let bytes_token = Rc::new(Cell::new(0i64));
            let bytes_token_cleanup = Rc::clone(&bytes_token);
            let tx_bytes = tx.clone();
            let wake_bytes = Arc::clone(&wake);
            let bytes_handler =
                BytesReceivedChangedEventHandler::create(Box::new(move |sender, _| {
                    let Some(dl_op) = sender else {
                        return Ok(());
                    };
                    let mut received = 0i64;
                    let mut total = -1i64;
                    let _ = unsafe { dl_op.BytesReceived(&mut received) };
                    let _ = unsafe { dl_op.TotalBytesToReceive(&mut total) };
                    let _ = tx_bytes.send(WebViewEvent::DownloadProgress {
                        download_id,
                        bytes_received: received.max(0),
                        total_bytes: (total > 0).then_some(total),
                    });
                    wake_bytes();
                    Ok(())
                }));
            let mut btok = 0i64;
            if unsafe { op.add_BytesReceivedChanged(&bytes_handler, &mut btok) }.is_ok() {
                bytes_token.set(btok);
            }

            let state_token = Rc::new(Cell::new(0i64));
            let state_token_cb = Rc::clone(&state_token);
            let downloads_cleanup = Rc::clone(&downloads_map);
            let tx_state = tx.clone();
            let wake_state = Arc::clone(&wake);
            let state_handler = StateChangedEventHandler::create(Box::new(move |sender, _| {
                let Some(dl_op) = sender else {
                    return Ok(());
                };
                let mut st = COREWEBVIEW2_DOWNLOAD_STATE(0);
                if unsafe { dl_op.State(&mut st) }.is_err() {
                    return Ok(());
                }
                let (state_str, is_paused) = if st == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
                    let mut can_resume = BOOL::default();
                    let resumable = unsafe { dl_op.CanResume(&mut can_resume) }.is_ok()
                        && can_resume.as_bool();
                    if resumable {
                        ("paused", true)
                    } else {
                        ("interrupted", false)
                    }
                } else {
                    (download_state_label(st), false)
                };
                let mut final_path_raw = PWSTR::null();
                let cur_dest = if unsafe { dl_op.ResultFilePath(&mut final_path_raw) }.is_ok() {
                    let p = take_pwstr(final_path_raw);
                    if p.is_empty() {
                        dest_path.clone()
                    } else {
                        p
                    }
                } else {
                    dest_path.clone()
                };
                let cur_filename =
                    sanitize_download_filename(&extract_download_filename(&cur_dest, &url));
                let _ = tx_state.send(WebViewEvent::DownloadState {
                    download_id,
                    tab_id,
                    url: url.clone(),
                    filename: cur_filename,
                    dest_path: cur_dest,
                    state: state_str.to_string(),
                });
                wake_state();
                if st == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED
                    || (st == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED && !is_paused)
                {
                    downloads_cleanup.borrow_mut().remove(&download_id);
                    let b_tok = bytes_token_cleanup.get();
                    if b_tok != 0 {
                        unsafe {
                            let _ = dl_op.remove_BytesReceivedChanged(b_tok);
                        }
                        bytes_token_cleanup.set(0);
                    }
                    let tok = state_token_cb.get();
                    if tok != 0 {
                        unsafe {
                            let _ = dl_op.remove_StateChanged(tok);
                        }
                        state_token_cb.set(0);
                    }
                }
                Ok(())
            }));
            let mut tok = 0i64;
            if unsafe { op.add_StateChanged(&state_handler, &mut tok) }.is_ok() {
                state_token.set(tok);
                downloads_map.borrow_mut().insert(
                    download_id,
                    ActiveDownloadEntry {
                        tab_id,
                        op,
                        dest_path: reserved_dest,
                        bytes_token: btok,
                        state_token: tok,
                    },
                );
            } else {
                if btok != 0 {
                    unsafe {
                        let _ = op.remove_BytesReceivedChanged(btok);
                    }
                }
                return Ok(());
            }

            let _ = tx.send(WebViewEvent::DownloadState {
                download_id,
                tab_id,
                url: url_for_start,
                filename: final_filename,
                dest_path: dest_path_for_start,
                state: "in_progress".to_string(),
            });
            wake();
            Ok(())
        }));
        unsafe {
            let _ = wv4.add_DownloadStarting(&handler, &mut token);
        }
        token
    })
}

