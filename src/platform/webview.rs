use std::path::PathBuf;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::ImageFormat;
use url::Url;

use crate::session::TabId;

const MAX_PREVIEW_WIDTH: u32 = 240;
const MAX_PREVIEW_HEIGHT: u32 = 140;
const MAX_PREVIEW_BYTES: usize = 40 * 1024;
const DEFAULT_JPEG_QUALITY: u8 = 72;

#[derive(Debug, Clone)]
pub enum WebViewEvent {
    EnvironmentReady {
        browser_pid: Option<u32>,
    },
    EnvironmentFailed(String),
    TabReady(TabId),
    TabFailed(TabId, String),
    TabFocused(TabId),
    TitleChanged(TabId, String),
    UrlChanged(TabId, String),
    NavigationCompleted(TabId),
    AudioStateChanged(TabId, bool),
    FullscreenChanged(TabId, bool),
    AcceleratorKey {
        vk: u16,
        ctrl: bool,
        shift: bool,
        alt: bool,
    },
    AdBlocked(TabId),
    OpenNewTab(String),
    DownloadState {
        download_id: u64,
        tab_id: TabId,
        url: String,
        filename: String,
        dest_path: String,
        state: String,
    },
    PreviewCaptured(TabId, PathBuf),
    FaviconCaptured {
        tab_id: TabId,
        source_url: String,
        png_bytes: Vec<u8>,
    },
    WebMessage(TabId, String),
    ScrollCaptured(TabId, f64),
    TabSlept {
        tab_id: TabId,
        preview_path: Option<PathBuf>,
        scroll_y: Option<f64>,
    },
}

/// Maps `COREWEBVIEW2_WEB_RESOURCE_CONTEXT` integer discriminants to Adblock resource type strings.
pub fn map_resource_context(ctx: i32) -> &'static str {
    match ctx {
        1 => "document",
        2 => "stylesheet",
        3 => "image",
        4 => "media",
        5 => "font",
        6 => "script",
        7 | 8 => "xmlhttprequest",
        11 => "websocket",
        14 => "ping",
        15 => "csp_report",
        _ => "other",
    }
}

/// Decodes PNG bytes, downscales preserving aspect ratio to fit within `240x140`
/// using the fast `Triangle` filter, and encodes an RGB8 JPEG (quality ~72, <= 40 KB target).
pub fn resize_preview_jpeg(png_bytes: &[u8]) -> Result<Vec<u8>, String> {
    if png_bytes.is_empty() {
        return Err("empty PNG preview buffer".to_string());
    }
    let img = image::load_from_memory_with_format(png_bytes, ImageFormat::Png)
        .map_err(|err| format!("failed to decode preview PNG: {err}"))?;
    if img.width() == 0 || img.height() == 0 {
        return Err("preview image has zero dimensions".to_string());
    }

    let resized = if img.width() > MAX_PREVIEW_WIDTH || img.height() > MAX_PREVIEW_HEIGHT {
        img.resize(MAX_PREVIEW_WIDTH, MAX_PREVIEW_HEIGHT, FilterType::Triangle)
    } else {
        img
    };
    let rgb = resized.to_rgb8();

    for quality in [DEFAULT_JPEG_QUALITY, 50, 35] {
        let mut out = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut out, quality);
        encoder
            .encode(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )
            .map_err(|err| format!("failed to encode preview JPEG: {err}"))?;
        if out.len() <= MAX_PREVIEW_BYTES || quality == 35 {
            return Ok(out);
        }
    }

    Err("failed to encode preview JPEG".to_string())
}

fn encode_js_string(value: &str) -> String {
    let json = serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_string());
    json.replace("</", "<\\/")
}

/// Builds an idempotent JS snippet that installs or replaces `<style id="__anvil_cosmetic">`.
pub fn build_cosmetic_inject_js(css: &str) -> String {
    let css_json = encode_js_string(css);
    format!(
        "(function(){{var id=\"__anvil_cosmetic\";var r=document.head||document.documentElement;if(!r)return;var s=document.getElementById(id);if(!s){{s=document.createElement(\"style\");s.id=id;r.appendChild(s);}}s.textContent={css_json};}})();"
    )
}

#[cfg(any(windows, test))]
fn build_find_js(query: &str, forward: bool) -> String {
    if query.is_empty() {
        "window.getSelection&&window.getSelection().removeAllRanges();".to_string()
    } else {
        let encoded = encode_js_string(query);
        let backwards = if forward { "false" } else { "true" };
        format!("window.find({encoded},false,{backwards},true,false,false,false);")
    }
}

/// Returns `true` only for `http:`, `https:`, or `about:blank` URIs safe to open in a tab/popup.
pub(crate) fn is_safe_popup_or_tab_uri(uri: &str) -> bool {
    let trimmed = uri.trim();
    if trimmed.eq_ignore_ascii_case("about:blank") {
        return true;
    }
    Url::parse(trimmed)
        .map(|parsed| matches!(parsed.scheme(), "http" | "https"))
        .unwrap_or(false)
}

/// Returns `true` for Google OAuth popup navigations or requests with explicit popup window
/// features (`HasPosition` or `HasSize`), ensuring `window.opener` is preserved while rejecting
/// unsafe schemes (`javascript:`, `file:`, `data:`, etc.).
pub fn is_oauth_or_popup_request(uri: &str, has_window_features: bool) -> bool {
    if !is_safe_popup_or_tab_uri(uri) {
        return false;
    }
    if has_window_features {
        return true;
    }
    let Ok(parsed) = Url::parse(uri.trim()) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    is_exact_or_subdomain(&lower, "accounts.google.com")
        || is_exact_or_subdomain(&lower, "oauth2.googleapis.com")
}

#[cfg(any(windows, test))]
pub(crate) fn classify_document_request<'a>(
    req_url: &'a str,
    source_url: &'a str,
    pending_main_nav: Option<&str>,
    track_main_nav: bool,
) -> (&'static str, &'a str) {
    if !track_main_nav || source_url.is_empty() || source_url.eq_ignore_ascii_case("about:blank") {
        return ("document", req_url);
    }
    if pending_main_nav.is_some_and(|pending| urls_equivalent(pending, req_url)) {
        ("document", req_url)
    } else {
        ("subdocument", source_url)
    }
}

#[cfg(any(windows, test))]
fn urls_equivalent(a: &str, b: &str) -> bool {
    let at = a.trim();
    let bt = b.trim();
    if at == bt {
        return true;
    }
    match (Url::parse(at), Url::parse(bt)) {
        (Ok(ua), Ok(ub)) => ua == ub,
        _ => false,
    }
}

#[cfg(test)]
fn is_http_or_https_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed
        .get(..7)
        .is_some_and(|p| p.eq_ignore_ascii_case("http://"))
        || trimmed
            .get(..8)
            .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
}

#[cfg(any(windows, test))]
fn update_home_flag_on_nav_starting(
    uri: &str,
    current_is_home: bool,
    pending_home_load: bool,
) -> (bool, bool) {
    let trimmed = uri.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("about:blank") {
        (current_is_home || pending_home_load, false)
    } else {
        (false, false)
    }
}

#[cfg(any(windows, test))]
fn is_allowed_home_message_source(is_home_page: bool, source_url: &str) -> bool {
    if !is_home_page {
        return false;
    }
    let trimmed = source_url.trim();
    trimmed.is_empty() || trimmed.eq_ignore_ascii_case("about:blank")
}

#[cfg(any(windows, test))]
fn should_navigate_on_wake(current_url: &str, target_url: &str) -> bool {
    !target_url.is_empty() && !urls_equivalent(current_url, target_url)
}

fn is_exact_or_subdomain(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

#[cfg(windows)]
mod win_host {
    use std::cell::{Cell, RefCell};
    use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
    use std::path::{Path, PathBuf};
    use std::rc::{Rc, Weak};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Arc, Once, RwLock};

    use webview2_com::Microsoft::Web::WebView2::Win32::{
        CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2Controller,
        ICoreWebView2CreateCoreWebView2ControllerCompletedHandler, ICoreWebView2Environment,
        ICoreWebView2Environment10, ICoreWebView2Settings4, ICoreWebView2_15, ICoreWebView2_19,
        ICoreWebView2_2, ICoreWebView2_4, ICoreWebView2_8,
        COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, COREWEBVIEW2_DOWNLOAD_STATE,
        COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED, COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED,
        COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, COREWEBVIEW2_KEY_EVENT_KIND,
        COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN, COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
    };
    use webview2_com::{
        take_pwstr, AcceleratorKeyPressedEventHandler, CapturePreviewCompletedHandler,
        ContainsFullScreenElementChangedEventHandler,
        CreateCoreWebView2ControllerCompletedHandler,
        CreateCoreWebView2EnvironmentCompletedHandler, DOMContentLoadedEventHandler,
        DocumentTitleChangedEventHandler, DownloadStartingEventHandler,
        ExecuteScriptCompletedHandler, FaviconChangedEventHandler, FocusChangedEventHandler,
        GetFaviconCompletedHandler, IsDocumentPlayingAudioChangedEventHandler,
        NavigationCompletedEventHandler, NavigationStartingEventHandler,
        NewWindowRequestedEventHandler, SourceChangedEventHandler, StateChangedEventHandler,
        WebMessageReceivedEventHandler, WebResourceRequestedEventHandler,
        WindowCloseRequestedEventHandler,
    };
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::System::Com::{IStream, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT,
    };
    use windows::Win32::UI::Shell::SHCreateMemStream;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongPtrW,
        IsWindow, RegisterClassExW, SetWindowLongPtrW, CW_USEDEFAULT, GWLP_USERDATA,
        WINDOW_EX_STYLE, WM_CLOSE, WM_DESTROY, WM_NCDESTROY, WM_SIZE, WNDCLASSEXW,
        WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };
    use windows_core::{w, BOOL, HSTRING, Interface, PCWSTR, PWSTR};

    use crate::adblock_engine::AdblockService;
    use crate::config::{atomic_write_bytes, AppPaths, HOME_PAGE_URL};
    use crate::session::TabId;
    use crate::ui::layout::Rect;

    use super::{
        build_cosmetic_inject_js, build_find_js, classify_document_request,
        is_allowed_home_message_source, is_oauth_or_popup_request,
        is_safe_popup_or_tab_uri, map_resource_context, resize_preview_jpeg,
        should_navigate_on_wake, update_home_flag_on_nav_starting, WebViewEvent,
    };

    const MAX_STREAM_BYTES: usize = 64 * 1024 * 1024;
    const MAX_FAVICON_BYTES: usize = 1024 * 1024;
    const MAX_WEB_MESSAGE_BYTES: usize = 64 * 1024;
    const POPUP_CLASS_NAME: PCWSTR = w!("AnvilBrowserOAuthPopup");
    const MIN_ZOOM: f64 = 0.25;
    const MAX_ZOOM: f64 = 5.0;
    const DEFAULT_POPUP_W: i32 = 520;
    const DEFAULT_POPUP_H: i32 = 680;

    static POPUP_CLASS_ONCE: Once = Once::new();

    type SharedQueue = Rc<RefCell<VecDeque<InternalMsg>>>;
    type WeakQueue = Weak<RefCell<VecDeque<InternalMsg>>>;
    type SharedPendingPopups = Rc<RefCell<HashMap<u64, isize>>>;
    type SharedCancelledPopups = Rc<RefCell<HashSet<u64>>>;
    type PendingMainNav = Rc<RefCell<Option<String>>>;

    #[derive(Clone)]
    struct SleepOpGuard {
        op_id: u64,
        active_op_id: Arc<AtomicU64>,
    }

    impl SleepOpGuard {
        fn is_active(&self) -> bool {
            self.active_op_id.load(Ordering::Acquire) == self.op_id
        }
    }

    struct PreviewWorkerResult {
        tab_id: TabId,
        op_id: u64,
        preview_path: Option<PathBuf>,
        is_sleep: bool,
    }

    #[derive(Clone)]
    struct SharedAdblockContext {
        adblock: Arc<RwLock<AdblockService>>,
        paused_domains: Arc<RwLock<BTreeSet<String>>>,
        adblock_enabled: Arc<AtomicBool>,
    }

    struct PendingTabRequest {
        gen: u64,
        parent_hwnd: isize,
        url: String,
        pending_html: Option<String>,
        bounds: Rect,
        scroll_y: f64,
        zoom_factor: f64,
        visible: bool,
        low_memory: bool,
        cancelled: bool,
    }

    struct SleepOp {
        op_id: u64,
        scroll_done: bool,
        preview_done: bool,
        scroll_y: Option<f64>,
        preview_path: Option<PathBuf>,
    }

    struct TabTokens {
        accelerator: i64,
        got_focus: i64,
        title: i64,
        source: i64,
        nav_starting: i64,
        nav_completed: i64,
        fullscreen: i64,
        new_window: i64,
        web_resource: i64,
        web_message: i64,
        dom_loaded: Option<i64>,
        download: Option<i64>,
        audio: Option<i64>,
        favicon_changed: Option<i64>,
    }

    struct LiveTab {
        controller: ICoreWebView2Controller,
        webview: ICoreWebView2,
        tokens: TabTokens,
        is_home_page: Rc<Cell<bool>>,
        pending_home_load: Rc<Cell<bool>>,
        pending_scroll_restore: Rc<Cell<Option<f64>>>,
        active_sleep_op: Arc<AtomicU64>,
        sleep_op: Option<SleepOp>,
    }

    struct PopupEntry {
        hwnd: HWND,
        controller: ICoreWebView2Controller,
        webview: ICoreWebView2,
        close_token: i64,
        web_resource_token: i64,
    }

    struct PopupWndState {
        popup_id: u64,
        queue: WeakQueue,
        wake_ui: Arc<dyn Fn() + Send + Sync>,
    }

    enum InternalMsg {
        EnvCreated(Result<ICoreWebView2Environment, String>),
        TabCreated {
            tab_id: TabId,
            gen: u64,
            result: Result<ICoreWebView2Controller, String>,
        },
        SleepScrollDone {
            tab_id: TabId,
            op_id: u64,
            scroll_y: Option<f64>,
        },
        PopupReady {
            popup_id: u64,
            hwnd: HWND,
            controller: ICoreWebView2Controller,
            webview: ICoreWebView2,
            close_token: i64,
            web_resource_token: i64,
        },
        ResizePopup(u64),
        ClosePopup(u64),
    }

    /// STA UI-thread host for all WebView2 controllers, adblock interception, OAuth popups,
    /// preview captures, and real tab unloading.
    pub struct WebViewManager {
        paths: AppPaths,
        is_private: bool,
        adblock_ctx: SharedAdblockContext,
        event_tx: Sender<WebViewEvent>,
        wake_ui: Arc<dyn Fn() + Send + Sync>,
        internal_queue: SharedQueue,
        preview_tx: Sender<PreviewWorkerResult>,
        preview_rx: Receiver<PreviewWorkerResult>,
        environment: Option<ICoreWebView2Environment>,
        env_initializing: bool,
        browser_pid: Option<u32>,
        next_gen: u64,
        next_op_id: u64,
        next_popup_id: Rc<Cell<u64>>,
        next_download_id: Rc<Cell<u64>>,
        pending_tabs: HashMap<TabId, PendingTabRequest>,
        creating_tabs: HashMap<TabId, PendingTabRequest>,
        tabs: HashMap<TabId, LiveTab>,
        pending_popups: SharedPendingPopups,
        cancelled_popups: SharedCancelledPopups,
        popups: HashMap<u64, PopupEntry>,
        password_autosave: bool,
        general_autofill: bool,
        download_dir: Arc<RwLock<Option<PathBuf>>>,
    }

    impl WebViewManager {
        pub fn new(
            paths: AppPaths,
            is_private: bool,
            adblock: Arc<RwLock<AdblockService>>,
            paused_domains: Arc<RwLock<BTreeSet<String>>>,
            adblock_enabled: Arc<AtomicBool>,
            event_tx: Sender<WebViewEvent>,
            wake_ui: Arc<dyn Fn() + Send + Sync>,
        ) -> Self {
            let (preview_tx, preview_rx) = mpsc::channel();
            Self {
                paths,
                is_private,
                adblock_ctx: SharedAdblockContext {
                    adblock,
                    paused_domains,
                    adblock_enabled,
                },
                event_tx,
                wake_ui,
                internal_queue: Rc::new(RefCell::new(VecDeque::new())),
                preview_tx,
                preview_rx,
                environment: None,
                env_initializing: false,
                browser_pid: None,
                next_gen: 1,
                next_op_id: 1,
                next_popup_id: Rc::new(Cell::new(1)),
                next_download_id: Rc::new(Cell::new(1)),
                pending_tabs: HashMap::new(),
                creating_tabs: HashMap::new(),
                tabs: HashMap::new(),
                pending_popups: Rc::new(RefCell::new(HashMap::new())),
                cancelled_popups: Rc::new(RefCell::new(HashSet::new())),
                popups: HashMap::new(),
                password_autosave: true,
                general_autofill: true,
                download_dir: Arc::new(RwLock::new(None)),
            }
        }

        pub fn init_environment(&mut self) -> Result<(), String> {
            if self.environment.is_some() || self.env_initializing {
                return Ok(());
            }
            self.paths
                .ensure_dirs()
                .map_err(|err| format!("failed to ensure browser directories: {err}"))?;

            let user_data_dir = HSTRING::from(self.paths.webview_profile_dir().as_os_str());
            let weak_q = Rc::downgrade(&self.internal_queue);
            let wake_ui = Arc::clone(&self.wake_ui);

            // Pass default options (`None`) so WebView2's desktop User-Agent, Sec-CH-UA headers,
            // and automation hygiene remain completely untouched.
            let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
                move |hr, env| {
                    let msg = match (hr, env) {
                        (Ok(()), Some(environment)) => InternalMsg::EnvCreated(Ok(environment)),
                        (Err(err), _) => {
                            InternalMsg::EnvCreated(Err(format!("WebView2 env error: {err}")))
                        }
                        (Ok(()), None) => InternalMsg::EnvCreated(Err(
                            "WebView2 returned null environment".to_string(),
                        )),
                    };
                    if let Some(dropped) = push_internal(&weak_q, &wake_ui, msg) {
                        cleanup_dropped_msg(dropped);
                    }
                    Ok(())
                },
            ));

            self.env_initializing = true;
            let res = unsafe {
                CreateCoreWebView2EnvironmentWithOptions(
                    PCWSTR::null(),
                    &user_data_dir,
                    None,
                    &handler,
                )
            };
            if let Err(err) = res {
                self.env_initializing = false;
                return Err(format!("CreateCoreWebView2EnvironmentWithOptions failed: {err}"));
            }
            Ok(())
        }

        pub fn is_ready(&self) -> bool {
            self.environment.is_some()
        }

        pub fn browser_process_id(&self) -> Option<u32> {
            self.browser_pid
        }

        pub fn create_or_wake_tab(
            &mut self,
            parent_hwnd: isize,
            tab_id: TabId,
            url: String,
            bounds: Rect,
            scroll_y: f64,
            zoom_factor: f64,
        ) {
            let safe_zoom = sanitize_zoom(zoom_factor);
            let safe_scroll = (scroll_y.is_finite() && scroll_y > 0.0).then_some(scroll_y);

            if let Some(tab) = self.tabs.get_mut(&tab_id) {
                tab.active_sleep_op.store(0, Ordering::Release);
                tab.sleep_op = None;
                apply_bounds(&tab.controller, bounds);
                apply_zoom(&tab.controller, safe_zoom);
                set_controller_visibility_and_memory(&tab.controller, &tab.webview, true, false);
                let current_url = read_webview_source(&tab.webview);
                if url.eq_ignore_ascii_case(HOME_PAGE_URL) {
                    // Do not pass `anvil://home` to Chromium Navigate(); caller invokes navigate_to_html.
                    return;
                }
                let will_navigate = should_navigate_on_wake(&current_url, &url);
                if will_navigate {
                    tab.is_home_page.set(false);
                    tab.pending_home_load.set(false);
                    tab.pending_scroll_restore.set(safe_scroll);
                    navigate_webview(&tab.webview, &url);
                }
                return;
            }

            if let Some(req) = self.creating_tabs.get_mut(&tab_id) {
                if !req.cancelled && req.parent_hwnd == parent_hwnd {
                    if !url.eq_ignore_ascii_case(HOME_PAGE_URL) && req.url != url {
                        req.pending_html = None;
                    }
                    req.url = url;
                    req.bounds = bounds;
                    req.scroll_y = safe_scroll.unwrap_or(0.0);
                    req.zoom_factor = safe_zoom;
                    req.visible = true;
                    req.low_memory = false;
                    return;
                }
            }

            let gen = self.alloc_gen();
            let req = PendingTabRequest {
                gen,
                parent_hwnd,
                url,
                pending_html: None,
                bounds,
                scroll_y: safe_scroll.unwrap_or(0.0),
                zoom_factor: safe_zoom,
                visible: true,
                low_memory: false,
                cancelled: false,
            };

            if let Some(env) = self.environment.clone() {
                self.creating_tabs.insert(tab_id, req);
                self.begin_tab_controller_creation(&env, tab_id, gen, parent_hwnd);
            } else {
                self.pending_tabs.insert(tab_id, req);
            }
        }

        pub fn set_tab_bounds(&mut self, tab_id: TabId, bounds: Rect) {
            if let Some(tab) = self.tabs.get(&tab_id) {
                apply_bounds(&tab.controller, bounds);
            } else if let Some(req) = self.creating_tabs.get_mut(&tab_id) {
                req.bounds = bounds;
            } else if let Some(req) = self.pending_tabs.get_mut(&tab_id) {
                req.bounds = bounds;
            }
        }

        pub fn set_tab_visible(&mut self, tab_id: TabId, visible: bool, low_memory: bool) {
            if let Some(tab) = self.tabs.get(&tab_id) {
                set_controller_visibility_and_memory(
                    &tab.controller,
                    &tab.webview,
                    visible,
                    low_memory,
                );
            } else if let Some(req) = self.creating_tabs.get_mut(&tab_id) {
                req.visible = visible;
                req.low_memory = low_memory;
            } else if let Some(req) = self.pending_tabs.get_mut(&tab_id) {
                req.visible = visible;
                req.low_memory = low_memory;
            }
        }

        pub fn capture_preview_only(&mut self, tab_id: TabId, preview_out_path: PathBuf) {
            let Some(tab) = self.tabs.get(&tab_id) else {
                return;
            };
            start_preview_capture(
                &tab.webview,
                tab_id,
                preview_out_path,
                self.event_tx.clone(),
                Arc::clone(&self.wake_ui),
                self.preview_tx.clone(),
                None,
            );
        }

        pub fn prepare_and_sleep_tab(&mut self, tab_id: TabId, preview_out_path: Option<PathBuf>) {
            if self.pending_tabs.remove(&tab_id).is_some() {
                self.emit_event(WebViewEvent::TabSlept {
                    tab_id,
                    preview_path: None,
                    scroll_y: None,
                });
                return;
            }

            if let Some(req) = self.creating_tabs.get_mut(&tab_id) {
                req.cancelled = true;
                self.emit_event(WebViewEvent::TabSlept {
                    tab_id,
                    preview_path: None,
                    scroll_y: None,
                });
                return;
            }

            let Some(tab) = self.tabs.get_mut(&tab_id) else {
                self.emit_event(WebViewEvent::TabSlept {
                    tab_id,
                    preview_path: None,
                    scroll_y: None,
                });
                return;
            };

            if tab.sleep_op.is_some() {
                return;
            }

            let op_id = self.next_op_id;
            self.next_op_id = self.next_op_id.wrapping_add(1).max(1);
            tab.active_sleep_op.store(op_id, Ordering::Release);
            let sleep_guard = SleepOpGuard {
                op_id,
                active_op_id: Arc::clone(&tab.active_sleep_op),
            };
            tab.sleep_op = Some(SleepOp {
                op_id,
                scroll_done: false,
                preview_done: false,
                scroll_y: None,
                preview_path: None,
            });

            let weak_q_scroll = Rc::downgrade(&self.internal_queue);
            let wake_scroll = Arc::clone(&self.wake_ui);
            let tx_scroll = self.event_tx.clone();
            let scroll_guard = sleep_guard.clone();
            let scroll_handler = ExecuteScriptCompletedHandler::create(Box::new(
                move |hr, result_json| {
                    if !scroll_guard.is_active() {
                        return Ok(());
                    }
                    let scroll_y = if hr.is_ok() {
                        serde_json::from_str::<f64>(&result_json)
                            .ok()
                            .filter(|v| v.is_finite() && *v >= 0.0)
                    } else {
                        None
                    };
                    if let Some(y) = scroll_y {
                        let _ = tx_scroll.send(WebViewEvent::ScrollCaptured(tab_id, y));
                    }
                    if let Some(dropped) = push_internal(
                        &weak_q_scroll,
                        &wake_scroll,
                        InternalMsg::SleepScrollDone {
                            tab_id,
                            op_id,
                            scroll_y,
                        },
                    ) {
                        cleanup_dropped_msg(dropped);
                    }
                    Ok(())
                },
            ));

            let scroll_err = unsafe { tab.webview.ExecuteScript(w!("window.scrollY || 0"), &scroll_handler) }
                .is_err();
            if scroll_err {
                if let Some(op) = tab.sleep_op.as_mut() {
                    op.scroll_done = true;
                }
            }

            let preview_started = match preview_out_path {
                Some(path) => start_preview_capture(
                    &tab.webview,
                    tab_id,
                    path,
                    self.event_tx.clone(),
                    Arc::clone(&self.wake_ui),
                    self.preview_tx.clone(),
                    Some(sleep_guard),
                ),
                None => false,
            };
            if !preview_started {
                if let Some(op) = tab.sleep_op.as_mut() {
                    op.preview_done = true;
                }
            }

            self.maybe_finish_sleep(tab_id);
        }

        pub fn close_tab(&mut self, tab_id: TabId) {
            self.pending_tabs.remove(&tab_id);
            if let Some(req) = self.creating_tabs.get_mut(&tab_id) {
                req.cancelled = true;
            }
            if let Some(tab) = self.tabs.remove(&tab_id) {
                teardown_live_tab(tab);
            }
        }

        pub fn close_all(&mut self) {
            self.pending_tabs.clear();
            for req in self.creating_tabs.values_mut() {
                req.cancelled = true;
            }
            let tabs: Vec<LiveTab> = self.tabs.drain().map(|(_, t)| t).collect();
            for tab in tabs {
                teardown_live_tab(tab);
            }
            let popups: Vec<PopupEntry> = self.popups.drain().map(|(_, p)| p).collect();
            for popup in popups {
                teardown_popup(popup);
            }
            let pending_popups: Vec<(u64, isize)> =
                self.pending_popups.borrow_mut().drain().collect();
            for (popup_id, raw_hwnd) in pending_popups {
                self.cancelled_popups.borrow_mut().insert(popup_id);
                destroy_window_if_valid(HWND(raw_hwnd as *mut _));
            }
            while let Some(msg) = self.internal_queue.borrow_mut().pop_front() {
                cleanup_dropped_msg(msg);
            }
            while self.preview_rx.try_recv().is_ok() {}
        }

        pub fn navigate(&mut self, tab_id: TabId, url: &str) {
            if url.eq_ignore_ascii_case(HOME_PAGE_URL) {
                return;
            }
            if let Some(tab) = self.tabs.get_mut(&tab_id) {
                tab.active_sleep_op.store(0, Ordering::Release);
                tab.sleep_op = None;
                tab.is_home_page.set(false);
                tab.pending_home_load.set(false);
                tab.pending_scroll_restore.set(None);
                navigate_webview(&tab.webview, url);
            } else if let Some(req) = self.creating_tabs.get_mut(&tab_id) {
                if !req.cancelled {
                    req.url = url.to_string();
                    req.pending_html = None;
                    req.scroll_y = 0.0;
                }
            } else if let Some(req) = self.pending_tabs.get_mut(&tab_id) {
                req.url = url.to_string();
                req.pending_html = None;
                req.scroll_y = 0.0;
            }
        }

        pub fn navigate_to_html(&mut self, tab_id: TabId, html: &str) {
            if let Some(tab) = self.tabs.get_mut(&tab_id) {
                tab.active_sleep_op.store(0, Ordering::Release);
                tab.sleep_op = None;
                tab.is_home_page.set(true);
                tab.pending_home_load.set(true);
                tab.pending_scroll_restore.set(None);
                navigate_webview_html(&tab.webview, html);
            } else if let Some(req) = self.creating_tabs.get_mut(&tab_id) {
                if !req.cancelled {
                    req.url = HOME_PAGE_URL.to_string();
                    req.pending_html = Some(html.to_string());
                    req.scroll_y = 0.0;
                }
            } else if let Some(req) = self.pending_tabs.get_mut(&tab_id) {
                req.url = HOME_PAGE_URL.to_string();
                req.pending_html = Some(html.to_string());
                req.scroll_y = 0.0;
            }
        }

        pub fn apply_autofill_settings(
            &mut self,
            password_autosave: bool,
            general_autofill: bool,
        ) {
            self.password_autosave = password_autosave;
            self.general_autofill = general_autofill;
            for tab in self.tabs.values() {
                apply_autofill_to_webview(&tab.webview, password_autosave, general_autofill);
            }
        }

        pub fn set_download_dir(&mut self, dir: Option<PathBuf>) {
            *self
                .download_dir
                .write()
                .unwrap_or_else(|e| e.into_inner()) = dir;
        }

        pub fn execute_script(&mut self, tab_id: TabId, script: &str) {
            if let Some(tab) = self.tabs.get(&tab_id) {
                let wide = HSTRING::from(script);
                unsafe {
                    let _ = tab.webview.ExecuteScript(&wide, None);
                }
            }
        }

        #[cfg(test)]
        pub(super) fn pending_tab_target(
            &self,
            tab_id: TabId,
        ) -> Option<(&str, Option<&str>)> {
            self.pending_tabs
                .get(&tab_id)
                .or_else(|| self.creating_tabs.get(&tab_id))
                .map(|req| (req.url.as_str(), req.pending_html.as_deref()))
        }

        #[cfg(test)]
        pub(super) fn autofill_settings(&self) -> (bool, bool) {
            (self.password_autosave, self.general_autofill)
        }

        #[cfg(test)]
        pub(super) fn current_download_dir(&self) -> Option<PathBuf> {
            self.download_dir
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
        }

        pub fn go_back(&mut self, tab_id: TabId) -> bool {
            let Some(tab) = self.tabs.get(&tab_id) else {
                return false;
            };
            let mut can_go_back = BOOL::default();
            if unsafe { tab.webview.CanGoBack(&mut can_go_back) }.is_err() || !can_go_back.as_bool() {
                return false;
            }
            unsafe { tab.webview.GoBack() }.is_ok()
        }

        pub fn go_forward(&mut self, tab_id: TabId) -> bool {
            let Some(tab) = self.tabs.get(&tab_id) else {
                return false;
            };
            let mut can_go_fwd = BOOL::default();
            if unsafe { tab.webview.CanGoForward(&mut can_go_fwd) }.is_err()
                || !can_go_fwd.as_bool()
            {
                return false;
            }
            unsafe { tab.webview.GoForward() }.is_ok()
        }

        pub fn reload(&mut self, tab_id: TabId) {
            if let Some(tab) = self.tabs.get(&tab_id) {
                unsafe {
                    let _ = tab.webview.Reload();
                }
            }
        }

        pub fn set_zoom(&mut self, tab_id: TabId, factor: f64) {
            if !factor.is_finite() {
                return;
            }
            let safe = sanitize_zoom(factor);
            if let Some(tab) = self.tabs.get(&tab_id) {
                apply_zoom(&tab.controller, safe);
            } else if let Some(req) = self.creating_tabs.get_mut(&tab_id) {
                req.zoom_factor = safe;
            } else if let Some(req) = self.pending_tabs.get_mut(&tab_id) {
                req.zoom_factor = safe;
            }
        }

        pub fn open_devtools(&mut self, tab_id: TabId) {
            if let Some(tab) = self.tabs.get(&tab_id) {
                unsafe {
                    let _ = tab.webview.OpenDevToolsWindow();
                }
            }
        }

        pub fn focus_tab(&mut self, tab_id: TabId) {
            if let Some(tab) = self.tabs.get(&tab_id) {
                unsafe {
                    let _ = tab
                        .controller
                        .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
        }

        pub fn exit_fullscreen(&mut self, tab_id: TabId) {
            if let Some(tab) = self.tabs.get(&tab_id) {
                unsafe {
                    let _ = tab.webview.ExecuteScript(
                        w!("if(document.fullscreenElement&&document.exitFullscreen){document.exitFullscreen().catch(()=>{});}"),
                        None,
                    );
                }
            }
        }

        pub fn find_in_page(&mut self, tab_id: TabId, query: &str, forward: bool) {
            let Some(tab) = self.tabs.get(&tab_id) else {
                return;
            };
            let js = build_find_js(query, forward);
            let script = HSTRING::from(js);
            unsafe {
                let _ = tab.webview.ExecuteScript(&script, None);
            }
        }

        pub fn poll_internal(&mut self) {
            loop {
                let next = self.internal_queue.borrow_mut().pop_front();
                let Some(msg) = next else {
                    break;
                };
                match msg {
                    InternalMsg::EnvCreated(Ok(env)) => self.handle_env_created(env),
                    InternalMsg::EnvCreated(Err(err)) => {
                        self.env_initializing = false;
                        self.emit_event(WebViewEvent::EnvironmentFailed(err));
                    }
                    InternalMsg::TabCreated {
                        tab_id,
                        gen,
                        result,
                    } => self.handle_tab_created(tab_id, gen, result),
                    InternalMsg::SleepScrollDone {
                        tab_id,
                        op_id,
                        scroll_y,
                    } => {
                        let matched = if let Some(op) =
                            self.tabs.get_mut(&tab_id).and_then(|t| t.sleep_op.as_mut())
                        {
                            if op.op_id == op_id {
                                op.scroll_y = scroll_y;
                                op.scroll_done = true;
                                true
                            } else {
                                false
                            }
                        } else {
                            false
                        };
                        if matched {
                            self.maybe_finish_sleep(tab_id);
                        }
                    }
                    InternalMsg::PopupReady {
                        popup_id,
                        hwnd,
                        controller,
                        webview,
                        close_token,
                        web_resource_token,
                    } => {
                        self.pending_popups.borrow_mut().remove(&popup_id);
                        let entry = PopupEntry {
                            hwnd,
                            controller,
                            webview,
                            close_token,
                            web_resource_token,
                        };
                        if self.cancelled_popups.borrow_mut().remove(&popup_id) {
                            teardown_popup(entry);
                        } else {
                            self.popups.insert(popup_id, entry);
                        }
                    }
                    InternalMsg::ResizePopup(popup_id) => {
                        if let Some(popup) = self.popups.get(&popup_id) {
                            resize_popup_controller(popup.hwnd, &popup.controller);
                        }
                    }
                    InternalMsg::ClosePopup(popup_id) => {
                        if let Some(popup) = self.popups.remove(&popup_id) {
                            teardown_popup(popup);
                        } else if let Some(raw_hwnd) =
                            self.pending_popups.borrow_mut().remove(&popup_id)
                        {
                            self.cancelled_popups.borrow_mut().insert(popup_id);
                            destroy_window_if_valid(HWND(raw_hwnd as *mut _));
                        }
                    }
                }
            }

            while let Ok(res) = self.preview_rx.try_recv() {
                if !res.is_sleep {
                    continue;
                }
                let matched = if let Some(op) = self
                    .tabs
                    .get_mut(&res.tab_id)
                    .and_then(|t| t.sleep_op.as_mut())
                {
                    if op.op_id == res.op_id {
                        op.preview_path = res.preview_path;
                        op.preview_done = true;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if matched {
                    self.maybe_finish_sleep(res.tab_id);
                }
            }
        }

        fn handle_env_created(&mut self, env: ICoreWebView2Environment) {
            self.env_initializing = false;
            self.environment = Some(env.clone());
            self.emit_event(WebViewEvent::EnvironmentReady {
                browser_pid: self.browser_pid,
            });

            let queued: Vec<(TabId, PendingTabRequest)> = self.pending_tabs.drain().collect();
            for (tab_id, req) in queued {
                let gen = req.gen;
                let parent_hwnd = req.parent_hwnd;
                self.creating_tabs.insert(tab_id, req);
                self.begin_tab_controller_creation(&env, tab_id, gen, parent_hwnd);
            }
        }

        fn begin_tab_controller_creation(
            &mut self,
            env: &ICoreWebView2Environment,
            tab_id: TabId,
            gen: u64,
            parent_hwnd: isize,
        ) {
            if parent_hwnd == 0 {
                self.creating_tabs.remove(&tab_id);
                self.emit_event(WebViewEvent::TabFailed(
                    tab_id,
                    "invalid parent HWND (0)".to_string(),
                ));
                return;
            }
            let hwnd = HWND(parent_hwnd as *mut _);
            let weak_q = Rc::downgrade(&self.internal_queue);
            let wake_ui = Arc::clone(&self.wake_ui);
            let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                move |hr, controller| {
                    let result = match (hr, controller) {
                        (Ok(()), Some(ctrl)) => Ok(ctrl),
                        (Err(err), _) => Err(format!("controller error: {err}")),
                        (Ok(()), None) => Err("WebView2 returned null controller".to_string()),
                    };
                    if let Some(dropped) = push_internal(
                        &weak_q,
                        &wake_ui,
                        InternalMsg::TabCreated {
                            tab_id,
                            gen,
                            result,
                        },
                    ) {
                        cleanup_dropped_msg(dropped);
                    }
                    Ok(())
                },
            ));

            if let Err(err) = create_controller_with_profile(env, self.is_private, hwnd, &handler) {
                self.creating_tabs.remove(&tab_id);
                self.emit_event(WebViewEvent::TabFailed(tab_id, err));
            }
        }

        fn handle_tab_created(
            &mut self,
            tab_id: TabId,
            gen: u64,
            result: Result<ICoreWebView2Controller, String>,
        ) {
            let Some(req) = self.creating_tabs.get(&tab_id) else {
                if let Ok(controller) = result {
                    unsafe {
                        let _ = controller.Close();
                    }
                }
                return;
            };
            if req.gen != gen {
                if let Ok(controller) = result {
                    unsafe {
                        let _ = controller.Close();
                    }
                }
                return;
            }
            let req = self.creating_tabs.remove(&tab_id).expect("checked above");
            let controller = match result {
                Ok(ctrl) => ctrl,
                Err(err) => {
                    if !req.cancelled {
                        self.emit_event(WebViewEvent::TabFailed(tab_id, err));
                    }
                    return;
                }
            };
            if req.cancelled {
                unsafe {
                    let _ = controller.Close();
                }
                return;
            }
            let Some(env) = self.environment.clone() else {
                unsafe {
                    let _ = controller.Close();
                }
                self.emit_event(WebViewEvent::TabFailed(
                    tab_id,
                    "WebView2 environment unavailable".to_string(),
                ));
                return;
            };
            let webview = match unsafe { controller.CoreWebView2() } {
                Ok(wv) => wv,
                Err(err) => {
                    unsafe {
                        let _ = controller.Close();
                    }
                    self.emit_event(WebViewEvent::TabFailed(
                        tab_id,
                        format!("CoreWebView2 query failed: {err}"),
                    ));
                    return;
                }
            };

            if self.browser_pid.is_none() {
                let mut pid = 0u32;
                if unsafe { webview.BrowserProcessId(&mut pid) }.is_ok() && pid != 0 {
                    self.browser_pid = Some(pid);
                }
            }

            let pending_scroll_restore =
                (req.scroll_y.is_finite() && req.scroll_y > 0.0).then_some(req.scroll_y);
            let scroll_cell = Rc::new(Cell::new(pending_scroll_restore));
            let is_home_cell = Rc::new(Cell::new(false));
            let pending_home_cell = Rc::new(Cell::new(false));

            apply_autofill_to_webview(&webview, self.password_autosave, self.general_autofill);

            let tokens = wire_tab_handlers(
                tab_id,
                req.parent_hwnd,
                &env,
                self.is_private,
                &controller,
                &webview,
                &self.adblock_ctx,
                &self.download_dir,
                &self.event_tx,
                &self.wake_ui,
                &self.internal_queue,
                &self.pending_popups,
                &self.cancelled_popups,
                &self.next_popup_id,
                &self.next_download_id,
                Rc::clone(&scroll_cell),
                Rc::clone(&is_home_cell),
                Rc::clone(&pending_home_cell),
            );

            apply_bounds(&controller, req.bounds);
            apply_zoom(&controller, sanitize_zoom(req.zoom_factor));
            set_controller_visibility_and_memory(&controller, &webview, req.visible, req.low_memory);

            if let Some(old) = self.tabs.insert(
                tab_id,
                LiveTab {
                    controller,
                    webview,
                    tokens,
                    is_home_page: is_home_cell,
                    pending_home_load: pending_home_cell,
                    pending_scroll_restore: scroll_cell,
                    active_sleep_op: Arc::new(AtomicU64::new(0)),
                    sleep_op: None,
                },
            ) {
                teardown_live_tab(old);
            }

            if let Some(html) = req.pending_html {
                if let Some(tab) = self.tabs.get(&tab_id) {
                    tab.is_home_page.set(true);
                    tab.pending_home_load.set(true);
                    tab.pending_scroll_restore.set(None);
                    navigate_webview_html(&tab.webview, &html);
                }
            } else if !req.url.is_empty() && !req.url.eq_ignore_ascii_case(HOME_PAGE_URL) {
                if let Some(tab) = self.tabs.get(&tab_id) {
                    navigate_webview(&tab.webview, &req.url);
                }
            }
            self.emit_event(WebViewEvent::TabReady(tab_id));
        }

        fn maybe_finish_sleep(&mut self, tab_id: TabId) {
            let ready = self
                .tabs
                .get(&tab_id)
                .and_then(|t| t.sleep_op.as_ref())
                .is_some_and(|op| op.scroll_done && op.preview_done);
            if !ready {
                return;
            }
            let Some(mut tab) = self.tabs.remove(&tab_id) else {
                return;
            };
            let op = tab.sleep_op.take().expect("sleep_op verified");
            teardown_live_tab(tab);
            self.emit_event(WebViewEvent::TabSlept {
                tab_id,
                preview_path: op.preview_path,
                scroll_y: op.scroll_y,
            });
        }

        fn alloc_gen(&mut self) -> u64 {
            let g = self.next_gen;
            self.next_gen = self.next_gen.wrapping_add(1).max(1);
            g
        }

        fn emit_event(&self, event: WebViewEvent) {
            let _ = self.event_tx.send(event);
            (self.wake_ui)();
        }
    }

    impl Drop for WebViewManager {
        fn drop(&mut self) {
            self.close_all();
        }
    }

    fn push_internal(
        weak_q: &WeakQueue,
        wake_ui: &Arc<dyn Fn() + Send + Sync>,
        msg: InternalMsg,
    ) -> Option<InternalMsg> {
        if let Some(q) = weak_q.upgrade() {
            q.borrow_mut().push_back(msg);
            wake_ui();
            None
        } else {
            Some(msg)
        }
    }

    fn cleanup_dropped_msg(msg: InternalMsg) {
        match msg {
            InternalMsg::TabCreated {
                result: Ok(controller),
                ..
            } => unsafe {
                let _ = controller.Close();
            },
            InternalMsg::PopupReady {
                hwnd,
                controller,
                webview,
                close_token,
                web_resource_token,
                ..
            } => teardown_popup(PopupEntry {
                hwnd,
                controller,
                webview,
                close_token,
                web_resource_token,
            }),
            _ => {}
        }
    }

    fn destroy_window_if_valid(hwnd: HWND) {
        if unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }

    fn sanitize_zoom(factor: f64) -> f64 {
        if factor.is_finite() {
            factor.clamp(MIN_ZOOM, MAX_ZOOM)
        } else {
            1.0
        }
    }

    fn create_controller_with_profile(
        env: &ICoreWebView2Environment,
        is_private: bool,
        hwnd: HWND,
        handler: &ICoreWebView2CreateCoreWebView2ControllerCompletedHandler,
    ) -> Result<(), String> {
        if is_private {
            let env10: ICoreWebView2Environment10 = env.cast().map_err(|err| {
                format!("Private mode requires ICoreWebView2Environment10: {err}")
            })?;
            let options = unsafe { env10.CreateCoreWebView2ControllerOptions() }
                .map_err(|err| format!("CreateCoreWebView2ControllerOptions failed: {err}"))?;
            unsafe { options.SetIsInPrivateModeEnabled(true) }
                .map_err(|err| format!("SetIsInPrivateModeEnabled failed: {err}"))?;
            unsafe { env10.CreateCoreWebView2ControllerWithOptions(hwnd, &options, handler) }
                .map_err(|err| format!("CreateCoreWebView2ControllerWithOptions failed: {err}"))
        } else {
            unsafe { env.CreateCoreWebView2Controller(hwnd, handler) }
                .map_err(|err| format!("CreateCoreWebView2Controller failed: {err}"))
        }
    }

    fn apply_bounds(controller: &ICoreWebView2Controller, bounds: Rect) {
        let rect = RECT {
            left: bounds.x,
            top: bounds.y,
            right: bounds.right(),
            bottom: bounds.bottom(),
        };
        unsafe {
            let _ = controller.SetBounds(rect);
        }
    }

    fn apply_zoom(controller: &ICoreWebView2Controller, factor: f64) {
        unsafe {
            let _ = controller.SetZoomFactor(factor);
        }
    }

    fn apply_autofill_to_webview(
        webview: &ICoreWebView2,
        password_autosave: bool,
        general_autofill: bool,
    ) {
        if let Ok(settings) = unsafe { webview.Settings() } {
            unsafe {
                let _ = settings.SetIsWebMessageEnabled(true);
            }
            if let Ok(settings4) = settings.cast::<ICoreWebView2Settings4>() {
                unsafe {
                    let _ = settings4.SetIsPasswordAutosaveEnabled(password_autosave);
                    let _ = settings4.SetIsGeneralAutofillEnabled(general_autofill);
                }
            }
        }
    }

    fn set_controller_visibility_and_memory(
        controller: &ICoreWebView2Controller,
        webview: &ICoreWebView2,
        visible: bool,
        low_memory: bool,
    ) {
        unsafe {
            let _ = controller.SetIsVisible(visible);
        }
        if let Ok(wv19) = webview.cast::<ICoreWebView2_19>() {
            let level = if low_memory {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else if visible {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            } else {
                return;
            };
            unsafe {
                let _ = wv19.SetMemoryUsageTargetLevel(level);
            }
        }
    }

    fn navigate_webview(webview: &ICoreWebView2, url: &str) {
        let wide = HSTRING::from(url);
        unsafe {
            let _ = webview.Navigate(&wide);
        }
    }

    fn navigate_webview_html(webview: &ICoreWebView2, html: &str) {
        let wide = HSTRING::from(html);
        unsafe {
            let _ = webview.NavigateToString(&wide);
        }
    }

    fn read_webview_source(webview: &ICoreWebView2) -> String {
        let mut raw = PWSTR::null();
        if unsafe { webview.Source(&mut raw) }.is_ok() {
            take_pwstr(raw)
        } else {
            String::new()
        }
    }

    fn read_webview_title(webview: &ICoreWebView2) -> String {
        let mut raw = PWSTR::null();
        if unsafe { webview.DocumentTitle(&mut raw) }.is_ok() {
            take_pwstr(raw)
        } else {
            String::new()
        }
    }

    fn attach_adblock_handler(
        webview: &ICoreWebView2,
        env: &ICoreWebView2Environment,
        adblock_ctx: &SharedAdblockContext,
        tab_id: Option<TabId>,
        pending_main_nav: Option<PendingMainNav>,
        event_tx: &Sender<WebViewEvent>,
        wake_ui: &Arc<dyn Fn() + Send + Sync>,
    ) -> i64 {
        unsafe {
            let _ = webview.AddWebResourceRequestedFilter(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            );
        }
        let env_clone = env.clone();
        let ctx = adblock_ctx.clone();
        let tx = event_tx.clone();
        let wake = Arc::clone(wake_ui);
        let handler = WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
            if !ctx.adblock_enabled.load(Ordering::Relaxed) {
                return Ok(());
            }
            let Some(args) = args else {
                return Ok(());
            };
            let Ok(req) = (unsafe { args.Request() }) else {
                return Ok(());
            };
            let mut uri_raw = PWSTR::null();
            if unsafe { req.Uri(&mut uri_raw) }.is_err() {
                return Ok(());
            }
            let req_url = take_pwstr(uri_raw);
            if req_url.is_empty() {
                return Ok(());
            }
            let mut resource_ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT(0);
            unsafe {
                let _ = args.ResourceContext(&mut resource_ctx);
            }
            let source_url = sender
                .as_ref()
                .map(read_webview_source)
                .unwrap_or_default();
            let (resource_type, page_url) = if resource_ctx.0 == 1 {
                let pending_ref = pending_main_nav.as_ref().map(|cell| cell.borrow());
                let pending_str = pending_ref.as_deref().and_then(|opt| opt.as_deref());
                classify_document_request(
                    req_url.as_str(),
                    source_url.as_str(),
                    pending_str,
                    pending_main_nav.is_some(),
                )
            } else {
                let ty = map_resource_context(resource_ctx.0);
                let page = if source_url.is_empty() {
                    req_url.as_str()
                } else {
                    source_url.as_str()
                };
                (ty, page)
            };

            let blocked = {
                let paused = ctx
                    .paused_domains
                    .read()
                    .unwrap_or_else(|e| e.into_inner());
                let engine = ctx.adblock.read().unwrap_or_else(|e| e.into_inner());
                engine
                    .check_request(&req_url, page_url, resource_type, &paused, true)
                    .blocked
            };
            if blocked {
                if let Ok(resp) = unsafe {
                    env_clone.CreateWebResourceResponse(None, 204, w!("No Content"), w!(""))
                } {
                    unsafe {
                        let _ = args.SetResponse(&resp);
                    }
                    if let Some(tid) = tab_id {
                        let _ = tx.send(WebViewEvent::AdBlocked(tid));
                        wake();
                    }
                }
            }
            Ok(())
        }));

        let mut token = 0i64;
        unsafe {
            let _ = webview.add_WebResourceRequested(&handler, &mut token);
        }
        token
    }

    fn inject_page_scripts(webview: &ICoreWebView2, adblock_ctx: &SharedAdblockContext) {
        let enabled = adblock_ctx.adblock_enabled.load(Ordering::Relaxed);
        if !enabled {
            return;
        }
        let page_url = read_webview_source(webview);
        if page_url.is_empty() {
            return;
        }
        let (cosmetic_css, yt_script) = {
            let paused = adblock_ctx
                .paused_domains
                .read()
                .unwrap_or_else(|e| e.into_inner());
            let engine = adblock_ctx.adblock.read().unwrap_or_else(|e| e.into_inner());
            let css = engine.cosmetic_css_for_page(&page_url, &paused, true);
            let yt = engine.youtube_mitigation_script(&page_url, &paused, true);
            (css, yt)
        };
        if let Some(css) = cosmetic_css {
            let js = HSTRING::from(build_cosmetic_inject_js(&css));
            unsafe {
                let _ = webview.ExecuteScript(&js, None);
            }
        }
        if let Some(yt_js) = yt_script {
            let js = HSTRING::from(yt_js);
            unsafe {
                let _ = webview.ExecuteScript(&js, None);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn wire_tab_handlers(
        tab_id: TabId,
        parent_hwnd: isize,
        env: &ICoreWebView2Environment,
        is_private: bool,
        controller: &ICoreWebView2Controller,
        webview: &ICoreWebView2,
        adblock_ctx: &SharedAdblockContext,
        download_dir: &Arc<RwLock<Option<PathBuf>>>,
        event_tx: &Sender<WebViewEvent>,
        wake_ui: &Arc<dyn Fn() + Send + Sync>,
        internal_queue: &SharedQueue,
        pending_popups: &SharedPendingPopups,
        cancelled_popups: &SharedCancelledPopups,
        next_popup_id: &Rc<Cell<u64>>,
        next_download_id: &Rc<Cell<u64>>,
        pending_scroll_restore: Rc<Cell<Option<f64>>>,
        is_home_page: Rc<Cell<bool>>,
        pending_home_load: Rc<Cell<bool>>,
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
                if let Some(action) =
                    crate::platform::window::shortcut_to_action(vk, ctrl, shift, alt)
                {
                    if crate::platform::window::should_intercept_webview_accelerator(action) {
                        unsafe {
                            let _ = args.SetHandled(true);
                        }
                        let _ = tx.send(WebViewEvent::AcceleratorKey {
                            vk,
                            ctrl,
                            shift,
                            alt,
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

        let mut nav_starting_token = 0i64;
        {
            let pending_nav = Rc::clone(&pending_main_nav);
            let is_home_for_nav = Rc::clone(&is_home_page);
            let pending_home_for_nav = Rc::clone(&pending_home_load);
            let handler = NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri_raw = PWSTR::null();
                    if unsafe { args.Uri(&mut uri_raw) }.is_ok() {
                        let uri = take_pwstr(uri_raw);
                        let (next_is_home, next_pending) = update_home_flag_on_nav_starting(
                            &uri,
                            is_home_for_nav.get(),
                            pending_home_for_nav.get(),
                        );
                        is_home_for_nav.set(next_is_home);
                        pending_home_for_nav.set(next_pending);
                        *pending_nav.borrow_mut() = Some(uri);
                    } else {
                        is_home_for_nav.set(false);
                        pending_home_for_nav.set(false);
                    }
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
            let handler = SourceChangedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    let url = read_webview_source(&wv);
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
            let mut token = 0i64;
            let handler = DOMContentLoadedEventHandler::create(Box::new(move |sender, _| {
                if let Some(wv) = sender {
                    inject_page_scripts(&wv, &ctx);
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
            let handler = NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
                *pending_nav.borrow_mut() = None;
                let nav_ok = args.is_some_and(|a| {
                    let mut ok = BOOL::default();
                    unsafe { a.IsSuccess(&mut ok) }.is_ok() && ok.as_bool()
                });
                if let Some(wv) = sender {
                    inject_page_scripts(&wv, &ctx);
                    if let Some(y) = scroll_cell.take() {
                        if nav_ok && y.is_finite() && y > 0.0 {
                            let js = HSTRING::from(format!("window.scrollTo(0, {y});"));
                            unsafe {
                                let _ = wv.ExecuteScript(&js, None);
                            }
                        }
                    }
                    let _ = tx.send(WebViewEvent::NavigationCompleted(tab_id));
                    wake();
                }
                Ok(())
            }));
            unsafe {
                let _ = webview.add_NavigationCompleted(&handler, &mut nav_completed_token);
            }
        }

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

        let download_token = webview.cast::<ICoreWebView2_4>().ok().map(|wv4| {
            let tx = event_tx.clone();
            let wake = Arc::clone(wake_ui);
            let dl_counter = Rc::clone(next_download_id);
            let dl_dir = Arc::clone(download_dir);
            let mut token = 0i64;
            let handler = DownloadStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else {
                    return Ok(());
                };
                let Ok(op) = (unsafe { args.DownloadOperation() }) else {
                    return Ok(());
                };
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
                let filename = sanitize_download_filename(&extract_download_filename(&dest_path, &url));
                let custom_dir = dl_dir
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                if let Some(dir) = custom_dir.filter(|d| d.is_dir()) {
                    let target = dir.join(&filename);
                    let target_w = HSTRING::from(target.as_os_str());
                    if unsafe { args.SetResultFilePath(&target_w) }.is_ok() {
                        dest_path = target.to_string_lossy().to_string();
                    }
                }

                let _ = tx.send(WebViewEvent::DownloadState {
                    download_id,
                    tab_id,
                    url: url.clone(),
                    filename: filename.clone(),
                    dest_path: dest_path.clone(),
                    state: "in_progress".to_string(),
                });
                wake();

                let state_token = Rc::new(Cell::new(0i64));
                let state_token_cb = Rc::clone(&state_token);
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
                    let state_str = download_state_label(st);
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
                    let cur_filename = extract_download_filename(&cur_dest, &url);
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
                        || st == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED
                    {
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
                }
                Ok(())
            }));
            unsafe {
                let _ = wv4.add_DownloadStarting(&handler, &mut token);
            }
            token
        });

        let web_resource_token = attach_adblock_handler(
            webview,
            env,
            adblock_ctx,
            Some(tab_id),
            Some(pending_main_nav),
            event_tx,
            wake_ui,
        );

        let mut web_message_token = 0i64;
        {
            let tx = event_tx.clone();
            let wake = Arc::clone(wake_ui);
            let is_home_for_msg = Rc::clone(&is_home_page);
            let handler = WebMessageReceivedEventHandler::create(Box::new(move |sender, args| {
                // Security guard: accept WebMessage ONLY from NavigateToString anvil://home.
                let Some(wv) = sender else {
                    return Ok(());
                };
                let wv_source = read_webview_source(&wv);
                if !is_allowed_home_message_source(is_home_for_msg.get(), &wv_source) {
                    return Ok(());
                }
                let Some(args) = args else {
                    return Ok(());
                };
                let mut arg_source_raw = PWSTR::null();
                if unsafe { args.Source(&mut arg_source_raw) }.is_ok() {
                    let arg_source = take_pwstr(arg_source_raw);
                    if !is_allowed_home_message_source(true, &arg_source) {
                        return Ok(());
                    }
                } else {
                    return Ok(());
                }
                let mut msg_raw = PWSTR::null();
                if unsafe { args.TryGetWebMessageAsString(&mut msg_raw) }.is_ok() {
                    let json = take_pwstr(msg_raw);
                    if !json.is_empty() && json.len() <= MAX_WEB_MESSAGE_BYTES {
                        let _ = tx.send(WebViewEvent::WebMessage(tab_id, json));
                        wake();
                    }
                }
                Ok(())
            }));
            unsafe {
                let _ = webview.add_WebMessageReceived(&handler, &mut web_message_token);
            }
        }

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

        let mut new_window_token = 0i64;
        {
            let env_popup = env.clone();
            let ctx_popup = adblock_ctx.clone();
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

                let features = read_window_features(&args);
                if !is_oauth_or_popup_request(&uri, features.has_features) {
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
                    unsafe {
                        let _ = args.SetHandled(false);
                        let _ = deferral.Complete();
                    }
                    return Ok(());
                };

                if let Some(pending) = weak_pending.upgrade() {
                    pending.borrow_mut().insert(popup_id, popup_hwnd.0 as isize);
                }

                let env_for_adblock = env_popup.clone();
                let ctx_for_adblock = ctx_popup.clone();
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
                            unsafe {
                                let _ = args_cb.SetHandled(false);
                                let _ = deferral_cb.Complete();
                            }
                            return Ok(());
                        }

                        let setup_ok = if hr.is_ok() {
                            if let Some(ctrl) = controller {
                                resize_popup_controller(popup_hwnd, &ctrl);
                                unsafe {
                                    let _ = ctrl.SetIsVisible(true);
                                }
                                if let Ok(popup_wv) = unsafe { ctrl.CoreWebView2() } {
                                    let wr_tok = attach_adblock_handler(
                                        &popup_wv,
                                        &env_for_adblock,
                                        &ctx_for_adblock,
                                        None,
                                        None,
                                        &tx_popup,
                                        &wake_popup,
                                    );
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
                            unsafe {
                                let _ = args_cb.SetHandled(false);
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
                    unsafe {
                        let _ = args.SetHandled(false);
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
            web_resource: web_resource_token,
            web_message: web_message_token,
            dom_loaded: dom_loaded_token,
            download: download_token,
            audio: audio_token,
            favicon_changed: favicon_changed_token,
        }
    }

    fn teardown_live_tab(tab: LiveTab) {
        tab.active_sleep_op.store(0, Ordering::Release);
        unsafe {
            let _ = tab
                .controller
                .remove_AcceleratorKeyPressed(tab.tokens.accelerator);
            let _ = tab.controller.remove_GotFocus(tab.tokens.got_focus);
            let _ = tab.webview.remove_DocumentTitleChanged(tab.tokens.title);
            let _ = tab.webview.remove_SourceChanged(tab.tokens.source);
            let _ = tab
                .webview
                .remove_NavigationStarting(tab.tokens.nav_starting);
            let _ = tab
                .webview
                .remove_NavigationCompleted(tab.tokens.nav_completed);
            let _ = tab
                .webview
                .remove_ContainsFullScreenElementChanged(tab.tokens.fullscreen);
            let _ = tab
                .webview
                .remove_NewWindowRequested(tab.tokens.new_window);
            let _ = tab
                .webview
                .remove_WebResourceRequested(tab.tokens.web_resource);
            let _ = tab
                .webview
                .remove_WebMessageReceived(tab.tokens.web_message);
            if let Some(tok) = tab.tokens.dom_loaded {
                if let Ok(wv2) = tab.webview.cast::<ICoreWebView2_2>() {
                    let _ = wv2.remove_DOMContentLoaded(tok);
                }
            }
            if let Some(tok) = tab.tokens.download {
                if let Ok(wv4) = tab.webview.cast::<ICoreWebView2_4>() {
                    let _ = wv4.remove_DownloadStarting(tok);
                }
            }
            if let Some(tok) = tab.tokens.audio {
                if let Ok(wv8) = tab.webview.cast::<ICoreWebView2_8>() {
                    let _ = wv8.remove_IsDocumentPlayingAudioChanged(tok);
                }
            }
            if let Some(tok) = tab.tokens.favicon_changed {
                if let Ok(wv15) = tab.webview.cast::<ICoreWebView2_15>() {
                    let _ = wv15.remove_FaviconChanged(tok);
                }
            }
            let _ = tab.controller.Close();
        }
        drop(tab);
    }

    fn teardown_popup(popup: PopupEntry) {
        unsafe {
            let _ = popup.webview.remove_WindowCloseRequested(popup.close_token);
            let _ = popup
                .webview
                .remove_WebResourceRequested(popup.web_resource_token);
            let _ = popup.controller.Close();
        }
        destroy_window_if_valid(popup.hwnd);
        drop(popup);
    }

    fn start_preview_capture(
        webview: &ICoreWebView2,
        tab_id: TabId,
        preview_out_path: PathBuf,
        event_tx: Sender<WebViewEvent>,
        wake_ui: Arc<dyn Fn() + Send + Sync>,
        preview_tx: Sender<PreviewWorkerResult>,
        sleep_guard: Option<SleepOpGuard>,
    ) -> bool {
        let Some(stream) = (unsafe { SHCreateMemStream(None) }) else {
            return false;
        };
        let stream_for_cb = stream.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |hr| {
            let is_sleep = sleep_guard.is_some();
            let op_id = sleep_guard.as_ref().map_or(0, |g| g.op_id);
            if sleep_guard.as_ref().is_some_and(|g| !g.is_active()) {
                return Ok(());
            }

            let png_bytes = if hr.is_ok() {
                read_istream_bytes(&stream_for_cb).ok()
            } else {
                None
            };

            let Some(png) = png_bytes else {
                if is_sleep {
                    let _ = preview_tx.send(PreviewWorkerResult {
                        tab_id,
                        op_id,
                        preview_path: None,
                        is_sleep: true,
                    });
                    wake_ui();
                }
                return Ok(());
            };

            let tx_fallback = preview_tx.clone();
            let wake_fallback = Arc::clone(&wake_ui);
            let spawned = std::thread::Builder::new()
                .name("anvil-preview-enc".to_string())
                .spawn(move || {
                    if sleep_guard.as_ref().is_some_and(|g| !g.is_active()) {
                        return;
                    }
                    let encoded = resize_preview_jpeg(&png);
                    if sleep_guard.as_ref().is_some_and(|g| !g.is_active()) {
                        return;
                    }
                    let saved = encoded
                        .and_then(|jpeg| {
                            atomic_write_bytes(&preview_out_path, &jpeg)
                                .map_err(|err| format!("failed to write preview JPEG: {err}"))
                        })
                        .ok()
                        .map(|()| preview_out_path);
                    if sleep_guard.as_ref().is_some_and(|g| !g.is_active()) {
                        return;
                    }
                    if let Some(ref path) = saved {
                        let _ = event_tx.send(WebViewEvent::PreviewCaptured(tab_id, path.clone()));
                    }
                    if is_sleep {
                        let _ = preview_tx.send(PreviewWorkerResult {
                            tab_id,
                            op_id,
                            preview_path: saved,
                            is_sleep: true,
                        });
                    }
                    wake_ui();
                });

            if spawned.is_err() && is_sleep {
                let _ = tx_fallback.send(PreviewWorkerResult {
                    tab_id,
                    op_id,
                    preview_path: None,
                    is_sleep: true,
                });
                wake_fallback();
            }
            Ok(())
        }));

        unsafe {
            webview.CapturePreview(
                COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                &stream,
                &handler,
            )
        }
        .is_ok()
    }

    fn read_istream_bytes(stream: &IStream) -> Result<Vec<u8>, String> {
        read_istream_bytes_capped(stream, MAX_STREAM_BYTES)
    }

    fn read_istream_bytes_capped(stream: &IStream, max_bytes: usize) -> Result<Vec<u8>, String> {
        unsafe {
            stream
                .Seek(0, STREAM_SEEK_SET, None)
                .map_err(|err| format!("IStream::Seek failed: {err}"))?;
        }
        let mut stat = STATSTG::default();
        unsafe {
            stream
                .Stat(&mut stat, STATFLAG_NONAME)
                .map_err(|err| format!("IStream::Stat failed: {err}"))?;
        }
        if stat.cbSize > max_bytes as u64 {
            return Err(format!("stream exceeded {max_bytes} byte limit"));
        }
        let expected = stat.cbSize as usize;
        let mut buf = Vec::with_capacity(expected.min(256 * 1024));
        let mut chunk = [0u8; 16 * 1024];
        loop {
            let mut bytes_read = 0u32;
            let hr = unsafe {
                stream.Read(
                    chunk.as_mut_ptr() as *mut _,
                    chunk.len() as u32,
                    Some(&mut bytes_read),
                )
            };
            if hr.is_err() {
                return Err(format!("IStream::Read failed: {hr:?}"));
            }
            if bytes_read == 0 {
                break;
            }
            let next_len = buf.len().saturating_add(bytes_read as usize);
            if next_len > max_bytes {
                return Err(format!("stream exceeded {max_bytes} byte limit"));
            }
            buf.extend_from_slice(&chunk[..bytes_read as usize]);
        }
        Ok(buf)
    }

    fn download_state_label(state: COREWEBVIEW2_DOWNLOAD_STATE) -> &'static str {
        if state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
            "completed"
        } else if state == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
            "interrupted"
        } else {
            "in_progress"
        }
    }

    fn extract_download_filename(dest_path: &str, url: &str) -> String {
        if let Some(name) = Path::new(dest_path)
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
        {
            return name.to_string();
        }
        if let Ok(parsed) = url::Url::parse(url) {
            if let Some(seg) = parsed
                .path_segments()
                .and_then(|mut s| s.next_back())
                .filter(|s| !s.is_empty())
            {
                return seg.to_string();
            }
        }
        "download".to_string()
    }

    pub(super) fn sanitize_download_filename(raw: &str) -> String {
        let leaf = raw
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("")
            .trim();
        let cleaned: String = leaf
            .chars()
            .filter(|&c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') && !c.is_control())
            .collect();
        let trimmed = cleaned.trim_matches(|c: char| c == ' ' || c == '.');
        if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
            "download".to_string()
        } else {
            trimmed.to_string()
        }
    }

    #[derive(Clone, Copy)]
    struct PopupFeatures {
        has_features: bool,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    }

    fn read_window_features(
        args: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2NewWindowRequestedEventArgs,
    ) -> PopupFeatures {
        let Ok(features) = (unsafe { args.WindowFeatures() }) else {
            return PopupFeatures {
                has_features: false,
                x: CW_USEDEFAULT,
                y: CW_USEDEFAULT,
                w: DEFAULT_POPUP_W,
                h: DEFAULT_POPUP_H,
            };
        };
        let mut has_pos = BOOL::default();
        let mut has_size = BOOL::default();
        unsafe {
            let _ = features.HasPosition(&mut has_pos);
            let _ = features.HasSize(&mut has_size);
        }
        let x = if has_pos.as_bool() {
            let mut left = 0u32;
            if unsafe { features.Left(&mut left) }.is_ok() {
                left.min(i32::MAX as u32) as i32
            } else {
                CW_USEDEFAULT
            }
        } else {
            CW_USEDEFAULT
        };
        let y = if has_pos.as_bool() {
            let mut top = 0u32;
            if unsafe { features.Top(&mut top) }.is_ok() {
                top.min(i32::MAX as u32) as i32
            } else {
                CW_USEDEFAULT
            }
        } else {
            CW_USEDEFAULT
        };
        let w = if has_size.as_bool() {
            let mut width = DEFAULT_POPUP_W as u32;
            if unsafe { features.Width(&mut width) }.is_ok() {
                width.clamp(400, 1400) as i32
            } else {
                DEFAULT_POPUP_W
            }
        } else {
            DEFAULT_POPUP_W
        };
        let h = if has_size.as_bool() {
            let mut height = DEFAULT_POPUP_H as u32;
            if unsafe { features.Height(&mut height) }.is_ok() {
                height.clamp(400, 960) as i32
            } else {
                DEFAULT_POPUP_H
            }
        } else {
            DEFAULT_POPUP_H
        };
        PopupFeatures {
            has_features: has_pos.as_bool() || has_size.as_bool(),
            x,
            y,
            w,
            h,
        }
    }

    fn ensure_popup_class_registered() -> HINSTANCE {
        let hmod = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
        let hinst = HINSTANCE(hmod.0);
        POPUP_CLASS_ONCE.call_once(|| {
            let hicon_large = crate::platform::window::load_app_icon(hinst, 32, 32);
            let hicon_small = crate::platform::window::load_app_icon(hinst, 16, 16);
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(popup_wnd_proc),
                hInstance: hinst,
                hIcon: hicon_large,
                hIconSm: hicon_small,
                lpszClassName: POPUP_CLASS_NAME,
                ..Default::default()
            };
            unsafe {
                let _ = RegisterClassExW(&wc);
            }
        });
        hinst
    }

    fn create_oauth_popup_window(
        owner_hwnd: isize,
        popup_id: u64,
        features: PopupFeatures,
        queue: &WeakQueue,
        wake_ui: &Arc<dyn Fn() + Send + Sync>,
    ) -> Result<HWND, String> {
        let hinst = ensure_popup_class_registered();
        let owner = (owner_hwnd != 0).then_some(HWND(owner_hwnd as *mut _));
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                POPUP_CLASS_NAME,
                w!("AnvilBrowser"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                features.x,
                features.y,
                features.w,
                features.h,
                owner,
                None,
                Some(hinst),
                None,
            )
        }
        .map_err(|err| format!("CreateWindowExW popup failed: {err}"))?;

        let state = Box::new(PopupWndState {
            popup_id,
            queue: queue.clone(),
            wake_ui: Arc::clone(wake_ui),
        });
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
        }
        Ok(hwnd)
    }

    fn resize_popup_controller(hwnd: HWND, controller: &ICoreWebView2Controller) {
        let mut rect = RECT::default();
        if unsafe { GetClientRect(hwnd, &mut rect) }.is_ok() {
            unsafe {
                let _ = controller.SetBounds(rect);
            }
        }
    }

    unsafe extern "system" fn popup_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_SIZE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PopupWndState;
                if !ptr.is_null() {
                    let state = &*ptr;
                    let _ = push_internal(
                        &state.queue,
                        &state.wake_ui,
                        InternalMsg::ResizePopup(state.popup_id),
                    );
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PopupWndState;
                if !ptr.is_null() {
                    let state = &*ptr;
                    if state.queue.upgrade().is_some() {
                        let _ = push_internal(
                            &state.queue,
                            &state.wake_ui,
                            InternalMsg::ClosePopup(state.popup_id),
                        );
                        return LRESULT(0);
                    }
                }
                destroy_window_if_valid(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const PopupWndState;
                if !ptr.is_null() {
                    let state = &*ptr;
                    let _ = push_internal(
                        &state.queue,
                        &state.wake_ui,
                        InternalMsg::ClosePopup(state.popup_id),
                    );
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_NCDESTROY => {
                let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PopupWndState;
                if !ptr.is_null() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(ptr));
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

#[cfg(windows)]
pub use win_host::WebViewManager;

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba, RgbaImage};
    use std::io::Cursor;

    fn make_synthetic_png(width: u32, height: u32) -> Vec<u8> {
        let mut img = RgbaImage::new(width, height);
        for (x, y, px) in img.enumerate_pixels_mut() {
            let r = ((x * 255) / width.max(1)) as u8;
            let g = ((y * 255) / height.max(1)) as u8;
            let b = (((x + y) * 127) / (width + height).max(1)) as u8;
            *px = Rgba([r, g, b, 255]);
        }
        let mut buf = Vec::new();
        img.write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
            .expect("encode synthetic PNG");
        buf
    }

    #[test]
    fn map_resource_context_covers_all_webview2_values() {
        assert_eq!(map_resource_context(1), "document");
        assert_eq!(map_resource_context(2), "stylesheet");
        assert_eq!(map_resource_context(3), "image");
        assert_eq!(map_resource_context(4), "media");
        assert_eq!(map_resource_context(5), "font");
        assert_eq!(map_resource_context(6), "script");
        assert_eq!(map_resource_context(7), "xmlhttprequest");
        assert_eq!(map_resource_context(8), "xmlhttprequest");
        assert_eq!(map_resource_context(0), "other");
        assert_eq!(map_resource_context(9), "other");
        assert_eq!(map_resource_context(10), "other");
        assert_eq!(map_resource_context(11), "websocket");
        assert_eq!(map_resource_context(12), "other");
        assert_eq!(map_resource_context(13), "other");
        assert_eq!(map_resource_context(14), "ping");
        assert_eq!(map_resource_context(15), "csp_report");
        assert_eq!(map_resource_context(16), "other");
        assert_eq!(map_resource_context(999), "other");
    }

    #[test]
    fn resize_preview_jpeg_downscales_and_rejects_corrupt_bytes() {
        let png = make_synthetic_png(800, 600);
        let jpeg = resize_preview_jpeg(&png).expect("valid PNG should resize to JPEG");
        assert!(jpeg.starts_with(&[0xFF, 0xD8, 0xFF]), "JPEG SOI header");
        assert!(
            jpeg.len() < 40 * 1024,
            "preview JPEG must be under 40 KB, got {} bytes",
            jpeg.len()
        );

        let decoded = image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg)
            .expect("decode output JPEG");
        assert!(decoded.width() <= 240, "width {}", decoded.width());
        assert!(decoded.height() <= 140, "height {}", decoded.height());
        assert!(decoded.width() > 0 && decoded.height() > 0);

        let small_png = make_synthetic_png(120, 80);
        let small_jpeg = resize_preview_jpeg(&small_png).expect("small PNG");
        let small_decoded = image::load_from_memory_with_format(&small_jpeg, ImageFormat::Jpeg)
            .expect("decode small JPEG");
        assert_eq!((small_decoded.width(), small_decoded.height()), (120, 80));

        assert!(resize_preview_jpeg(b"").is_err());
        assert!(resize_preview_jpeg(b"not a png at all").is_err());
    }

    #[test]
    fn build_cosmetic_inject_js_safely_escapes_special_and_utf8_content() {
        let css = ".ad[data-tr=\"şekerığüöç\"] { display: none !important; }\n/* </script> ' \\ */";
        let js = build_cosmetic_inject_js(css);
        assert!(js.contains("__anvil_cosmetic"));
        assert!(js.contains("if(!r)return;"));
        assert!(!js.contains("</script>"), "raw </script> must not appear");
        assert!(js.contains("şekerığüöç"));
        assert!(js.contains("\\n"));
        assert!(js.contains("\\\""));
    }

    #[test]
    fn build_find_js_encodes_query_safely() {
        assert!(build_find_js("", true).contains("removeAllRanges"));
        let js = build_find_js("a\"b</script>ş", false);
        assert!(!js.contains("</script>"));
        assert!(js.contains("true,true,false,false,false"));
        assert!(build_find_js("hello", true).contains("false,true,false,false,false"));
    }

    #[test]
    fn is_oauth_or_popup_request_distinguishes_oauth_and_popups() {
        assert!(is_oauth_or_popup_request(
            "https://accounts.google.com/o/oauth2/v2/auth",
            false
        ));
        assert!(is_oauth_or_popup_request(
            "https://oauth2.googleapis.com/token",
            false
        ));
        assert!(is_oauth_or_popup_request(
            "https://sub.accounts.google.com/login",
            false
        ));
        assert!(is_oauth_or_popup_request("https://example.com/popup", true));
        assert!(is_oauth_or_popup_request("about:blank", true));

        // Unsafe schemes must be rejected even with explicit window features.
        assert!(!is_oauth_or_popup_request("javascript:alert(1)", true));
        assert!(!is_oauth_or_popup_request("file:///C:/Windows/win.ini", true));
        assert!(!is_oauth_or_popup_request("data:text/html,<script>", true));
        assert!(!is_safe_popup_or_tab_uri("javascript:alert(1)"));
        assert!(!is_safe_popup_or_tab_uri("file:///C:/secret.txt"));
        assert!(!is_safe_popup_or_tab_uri("data:text/html,hi"));
        assert!(is_safe_popup_or_tab_uri("about:blank"));
        assert!(is_safe_popup_or_tab_uri("https://example.com"));

        assert!(!is_oauth_or_popup_request("https://example.com/article", false));
        assert!(!is_oauth_or_popup_request(
            "https://evil-accounts.google.com/",
            false
        ));
        assert!(!is_oauth_or_popup_request(
            "https://accounts.google.com.evil.com/",
            false
        ));
        assert!(!is_oauth_or_popup_request("about:blank", false));
        assert!(!is_oauth_or_popup_request("not a url", false));
    }

    #[test]
    fn classify_document_request_separates_main_nav_from_iframes() {
        assert_eq!(
            classify_document_request(
                "https://news.example.com",
                "",
                Some("https://news.example.com"),
                true
            ),
            ("document", "https://news.example.com")
        );
        assert_eq!(
            classify_document_request(
                "https://news.example.com/",
                "https://prev.example.com/",
                Some("https://news.example.com"),
                true
            ),
            ("document", "https://news.example.com/")
        );
        assert_eq!(
            classify_document_request(
                "https://ads.tracker.test/frame",
                "https://paused.example.com/",
                None,
                true
            ),
            ("subdocument", "https://paused.example.com/")
        );
        assert_eq!(
            classify_document_request(
                "https://accounts.google.com/login",
                "https://other.example.com/",
                None,
                false
            ),
            ("document", "https://accounts.google.com/login")
        );
    }

    #[cfg(windows)]
    #[test]
    fn map_resource_context_matches_webview2_constants() {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_CSP_VIOLATION_REPORT,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_OTHER,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST,
        };
        assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT.0), "document");
        assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET.0), "stylesheet");
        assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE.0), "image");
        assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA.0), "media");
        assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT.0), "font");
        assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT.0), "script");
        assert_eq!(
            map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST.0),
            "xmlhttprequest"
        );
        assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH.0), "xmlhttprequest");
        assert_eq!(
            map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET.0),
            "websocket"
        );
        assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING.0), "ping");
        assert_eq!(
            map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_CSP_VIOLATION_REPORT.0),
            "csp_report"
        );
        assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL.0), "other");
        assert_eq!(map_resource_context(COREWEBVIEW2_WEB_RESOURCE_CONTEXT_OTHER.0), "other");
    }

    #[test]
    fn should_navigate_on_wake_uses_url_equivalence() {
        assert!(!should_navigate_on_wake("https://example.com/", "https://example.com"));
        assert!(!should_navigate_on_wake("https://example.com", "https://example.com/"));
        assert!(!should_navigate_on_wake("https://example.com/page", ""));
        assert!(should_navigate_on_wake("", "https://example.com/"));
        assert!(should_navigate_on_wake(
            "https://example.com/a",
            "https://example.com/b"
        ));
    }

    #[test]
    fn home_web_message_security_guards_block_external_origins() {
        assert!(is_allowed_home_message_source(true, ""));
        assert!(is_allowed_home_message_source(true, "   "));
        assert!(is_allowed_home_message_source(true, "about:blank"));
        assert!(is_allowed_home_message_source(true, "ABOUT:BLANK"));

        assert!(!is_allowed_home_message_source(false, ""));
        assert!(!is_allowed_home_message_source(false, "about:blank"));
        assert!(!is_allowed_home_message_source(true, "https://example.com/"));
        assert!(!is_allowed_home_message_source(true, "http://localhost:8080/"));
        assert!(!is_allowed_home_message_source(true, "file:///C:/evil.html"));

        assert!(is_http_or_https_url("http://example.com"));
        assert!(is_http_or_https_url("HTTPS://EXAMPLE.COM/path"));
        assert!(!is_http_or_https_url("about:blank"));
        assert!(!is_http_or_https_url("anvil://home"));
        assert!(!is_http_or_https_url(""));

        // Initial empty/about:blank navigation and NavigateToString's second about:blank
        // both keep is_home_page = true while consuming pending_home_load.
        assert_eq!(
            update_home_flag_on_nav_starting("about:blank", true, true),
            (true, false)
        );
        assert_eq!(
            update_home_flag_on_nav_starting("about:blank", true, false),
            (true, false)
        );
        assert_eq!(
            update_home_flag_on_nav_starting("ABOUT:BLANK", false, true),
            (true, false)
        );
        assert_eq!(
            update_home_flag_on_nav_starting("", true, false),
            (true, false)
        );
        // Once on an external page (is_home_page == false), about:blank stays false.
        assert_eq!(
            update_home_flag_on_nav_starting("about:blank", false, false),
            (false, false)
        );
        assert_eq!(
            update_home_flag_on_nav_starting("", false, false),
            (false, false)
        );
        for other in [
            "https://example.com/",
            "http://localhost:8080/",
            "data:text/html,<script>x</script>",
            "file:///C:/evil.html",
            "blob:https://example.com/123",
        ] {
            assert_eq!(
                update_home_flag_on_nav_starting(other, true, true),
                (false, false),
                "uri={other}"
            );
            assert_eq!(
                update_home_flag_on_nav_starting(other, true, false),
                (false, false),
                "uri={other}"
            );
            assert_eq!(
                update_home_flag_on_nav_starting(other, false, false),
                (false, false),
                "uri={other}"
            );
        }
        // Double about:blank during initial home load stays home; navigating to https resets it;
        // subsequent about:blank stays false.
        let (h1, p1) = update_home_flag_on_nav_starting("about:blank", true, true);
        assert_eq!((h1, p1), (true, false));
        let (h2, p2) = update_home_flag_on_nav_starting("about:blank", h1, p1);
        assert_eq!((h2, p2), (true, false));
        let (h3, p3) = update_home_flag_on_nav_starting("https://example.com/", h2, p2);
        assert_eq!((h3, p3), (false, false));
        let (h4, p4) = update_home_flag_on_nav_starting("about:blank", h3, p3);
        assert_eq!((h4, p4), (false, false));
    }

    #[cfg(windows)]
    #[test]
    fn webview_manager_sleep_uninitialized_tab_emits_tab_slept() {
        use std::sync::atomic::AtomicBool;
        use std::sync::mpsc;
        use std::sync::{Arc, RwLock};
        use crate::adblock_engine::AdblockService;
        use crate::config::AppPaths;
        use crate::ui::layout::Rect;

        let (tx, rx) = mpsc::channel();
        let mut mgr = WebViewManager::new(
            AppPaths::from_base(std::env::temp_dir().join("anvil_wv_unit")),
            false,
            Arc::new(RwLock::new(AdblockService::from_rules_for_test(&[]))),
            Arc::new(RwLock::new(std::collections::BTreeSet::new())),
            Arc::new(AtomicBool::new(true)),
            tx,
            Arc::new(|| {}),
        );

        assert!(!mgr.is_ready());
        assert_eq!(mgr.browser_process_id(), None);

        mgr.create_or_wake_tab(0, 42, "https://example.com".to_string(), Rect::new(0, 0, 800, 600), 120.0, 1.25);
        mgr.prepare_and_sleep_tab(42, Some(PathBuf::from("unused.jpg")));
        match rx.try_recv().expect("expected TabSlept event") {
            WebViewEvent::TabSlept {
                tab_id,
                preview_path,
                scroll_y,
            } => {
                assert_eq!(tab_id, 42);
                assert_eq!(preview_path, None);
                assert_eq!(scroll_y, None);
            }
            other => panic!("unexpected event: {other:?}"),
        }

        // Private mode passes `None` preview path and still sleeps cleanly with zero disk capture.
        mgr.create_or_wake_tab(0, 43, "https://example.org".to_string(), Rect::new(0, 0, 800, 600), 0.0, 1.0);
        mgr.prepare_and_sleep_tab(43, None);
        assert!(matches!(
            rx.try_recv(),
            Ok(WebViewEvent::TabSlept {
                tab_id: 43,
                preview_path: None,
                scroll_y: None,
            })
        ));

        // Sleeping an unknown tab also completes cleanly without hanging.
        mgr.prepare_and_sleep_tab(999, Some(PathBuf::from("unused.jpg")));
        assert!(matches!(
            rx.try_recv(),
            Ok(WebViewEvent::TabSlept {
                tab_id: 999,
                scroll_y: None,
                ..
            })
        ));

        // Queueing anvil://home HTML and navigating away before controller creation updates pending state.
        mgr.create_or_wake_tab(
            0,
            44,
            crate::config::HOME_PAGE_URL.to_string(),
            Rect::new(0, 0, 800, 600),
            0.0,
            1.0,
        );
        mgr.navigate_to_html(44, "<!DOCTYPE html><title>Home</title>");
        assert_eq!(
            mgr.pending_tab_target(44),
            Some((
                crate::config::HOME_PAGE_URL,
                Some("<!DOCTYPE html><title>Home</title>")
            ))
        );
        mgr.navigate(44, "https://www.google.com/search?q=anvil");
        assert_eq!(
            mgr.pending_tab_target(44),
            Some(("https://www.google.com/search?q=anvil", None))
        );
        mgr.navigate(44, crate::config::HOME_PAGE_URL);
        assert_eq!(
            mgr.pending_tab_target(44),
            Some(("https://www.google.com/search?q=anvil", None))
        );
        mgr.close_tab(44);
        assert_eq!(mgr.pending_tab_target(44), None);

        // Autofill and download dir state update cleanly even before controllers exist.
        assert_eq!(mgr.autofill_settings(), (true, true));
        mgr.apply_autofill_settings(false, true);
        assert_eq!(mgr.autofill_settings(), (false, true));
        assert_eq!(mgr.current_download_dir(), None);
        let custom_dir = PathBuf::from(r"C:\Temp\AnvilDownloads");
        mgr.set_download_dir(Some(custom_dir.clone()));
        assert_eq!(mgr.current_download_dir(), Some(custom_dir));
        mgr.execute_script(999, "1+1");
    }

    #[cfg(windows)]
    #[test]
    fn sanitize_download_filename_blocks_traversal_and_invalid_chars() {
        assert_eq!(
            win_host::sanitize_download_filename(r"..\..\Windows\evil:file?.exe"),
            "evilfile.exe"
        );
        assert_eq!(win_host::sanitize_download_filename(".."), "download");
        assert_eq!(win_host::sanitize_download_filename("   ...  "), "download");
        assert_eq!(
            win_host::sanitize_download_filename("report_2026.pdf"),
            "report_2026.pdf"
        );
        assert_eq!(
            win_host::sanitize_download_filename("https://host/dir/arşiv.zip"),
            "arşiv.zip"
        );
    }
}
