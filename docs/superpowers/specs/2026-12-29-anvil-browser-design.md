# AnvilBrowser — Design Specification

**Date:** 2026-12-29  
**Platform:** Windows 10 / Windows 11 (`x86_64`)  
**Language:** Rust (`rustc 1.100+`)  
**Project Directory:** `c:\Users\Bilgi_Islem_2\Documents\Antigravity\AnvilBrowser`

---

## 1. Intent & Why

AnvilBrowser is a daily-use Windows desktop web browser built in Rust for a user who needs **Chrome-level web compatibility** (modern web apps, WebGL2/WebGPU, Unity WebGL browser games, YouTube, Spotify/Netflix DRM, Google Account Sign-In, Google Flow, and DevTools) while **substantially reducing daily RAM and CPU consumption** compared to Chrome.

Because active web pages are inherently bound by the rendering engine (Blink/V8/GPU), AnvilBrowser achieves real, measurable resource savings through four architectural pillars:
1. **Zero Chrome background bloat** — no telemetry, sync daemons, preloading services, or extension processes.
2. **Real tab unloading (tab suspension)** — inactive tabs destroy their WebView2 instance completely (dropping renderer RAM to ~0 MB) while keeping lightweight metadata, navigation stack, scroll state, and a cached preview thumbnail (~20 KB) in Rust memory.
3. **Native Rust ad & tracker blocking** — blocks unwanted third-party scripts and trackers before download/execution, hides empty ad slots cosmetically, and mitigates video ads without heavy JS browser extensions.
4. **Ultra-lightweight native Rust UI chrome** — single frameless Win32 window with native Rust UI painting (< 25 MB total chrome RAM, 0% idle CPU) instead of spawning extra web renderer processes for the browser interface.

---

## 2. Goals, Non-Goals, and Anti-Goals

### Goals
- **Full modern web & media parity on Windows:** WebGL2, WebGPU, WebAssembly, SharedArrayBuffer, WebAudio, WebRTC, Gamepad API, Pointer Lock API, HTML5 Fullscreen API, persistent storage (`IndexedDB` / `LocalStorage`), Widevine/PlayReady DRM (Spotify Web, Netflix), H.264/AAC/VP9/AV1 codecs, and DevTools (`F12`).
- **Google Flow & Google Sign-In compatibility:** Seamless login via `accounts.google.com` (including OAuth popups) and smooth usage of Google Flow (`labs.google/fx/tools/flow`), including file upload/drag-and-drop, video export/downloads, and uninterrupted long-running generations.
- **Browser game readiness (Unity WebGL, Godot Web, itch.io, Poki):** True borderless fullscreen when requested by a game, unobstructed Pointer Lock and keyboard routing, persistent game saves, and smart sleep protection so active/audio games are never killed.
- **Built-in full-protection ad & tracker blocker:** Native Rust network-level filter engine (`adblock-rust` + EasyList/EasyPrivacy), cosmetic CSS hiding for blank ad boxes, lightweight YouTube ad mitigation, live per-tab blocked count, and one-click per-site pause/resume.
- **Aggressive yet safe resource management:** Automatic idle tab sleeping, one-click "Tüm Pasif Sekmeleri Uyut", workspace-switch auto-sleeping (with safety grace period), WebView2 low-memory mode on hidden tabs, and an honest live RAM monitor covering the full browser process tree.
- **N1 — Zen Precision UI (Zero-Occlusion):** Ultra-slim 36 px top bar, user-controlled 48 px / 190 px minimal left icon rail (`Ctrl+B`), inset rounded web canvas where **zero webpage buttons are ever occluded**, instant tab hover page preview popovers (even for sleeping tabs at 0 MB), **Split View** (side-by-side 2 tabs), **Workspaces** (tab groups), and **8 built-in UI/UX Pro themes** selectable live in Settings.
- **Core daily browser utilities:** Unlimited multi-tab management, bookmarks, history, download manager, find-in-page (`Ctrl+F`), zoom (`Ctrl+±/0`), and isolated Private (`InPrivate`) windows.

### Non-Goals (v1)
- Chrome Web Store extension support (`.crx` / Manifest V3 extension runtime).
- Multiple concurrent normal browser windows (`Ctrl+N`) and Windows default-browser protocol registration / external URL CLI forwarding (deferred to v2; v1 uses a single normal window with Split View + Workspaces, plus `Ctrl+Shift+N` Private windows and OAuth popups).
- Cloud account sync or built-in password manager (candidates for v2).
- macOS or Linux builds in v1 (keep state/adblock/storage modules OS-agnostic for future portability without compromising Windows WebView2 quality).
- Writing a custom HTML/CSS/JS rendering engine from scratch.

### Anti-Goals (Failure Conditions)
- **Heavy UI shell:** Spawning WebView2 renderer processes just to render browser UI chrome.
- **Occluded web content or airspace bugs:** Chrome covering YouTube's search bar, Spotify's sidebar, or Google Flow's top/left toolbars, or hover popovers clipping behind WebView2.
- **Breaking Google Auth / Google Flow:** Modifying User-Agent/Client Hints in a way that triggers Google's "This browser or app may not be secure" block, breaking OAuth `window.opener`, or shipping over-aggressive adblock rules that break Google Labs APIs.
- **Data/progress loss from tab sleep:** Sleeping a tab that is visible (single or Split View), playing audio, pinned/protected, on a never-sleep domain (`labs.google`), or actively downloading.
- **Emoji-based structural UI icons or unreadable theme contrast:** Every structural icon must be a crisp vector SVG, and all 8 themes must maintain >= 4.5:1 text contrast.

---

## 3. Approaches Considered

| Approach | Summary | Trade-Offs | Decision |
|---|---|---|---|
| **1. Rust + Windows WebView2 (`webview2-com` + `windows`) + Native Win32/Rust Chrome** | Rust owns the frameless window, native UI painting, transient hover/menu popup HWNDs, `adblock-rust` filter engine, tab/workspace lifecycle, and persistence; Windows Evergreen WebView2 renders web pages. | Small binary (~10–20 MB), zero codec/DRM licensing issues (H.264/AAC/Widevine/PlayReady included), full WebGL2/WebGPU/DevTools/Google compatibility, native `WebResourceRequested` adblocking and `CapturePreview` thumbnails, real tab unloading. Trade-off: no Chrome Web Store extensions. | **Selected** |
| **2. Rust + CEF (Chromium Embedded Framework)** | Bundle a full Chromium runtime directly inside the Rust app. | ~250–350 MB bundle, higher baseline RAM, Widevine DRM (Spotify/Netflix) blocked without a Google corporate license, H.264/AAC requires multi-hour custom CEF builds, and Chrome extensions still only partially work. | **Rejected** |
| **3. Forking Chromium (Brave / Vivaldi model)** | Maintain a fork of Chromium's 35M+ line C++ codebase with Rust additions. | Only way to get 100% Chrome Web Store parity, but requires 100+ GB build space and hours per build; not a Rust project. | **Rejected** |
| **4. Custom Engine / Servo** | Build or embed a pure-Rust rendering engine. | Cannot reliably run Google Flow, Unity WebGL edge cases, or Widevine DRM for daily use today. | **Rejected** |

---

## 4. Product & UX Specification (User-Decided)

### 4.1 Layout: N1 — Zen Precision (Zero-Occlusion Frame)
The main frameless Win32 window divides cleanly into three non-overlapping regions, so **no web site control is ever occluded**:

1. **Ultra-Slim Top Bar (~36 px height):**
   - Left: Sidebar toggle button (`◧`, `Ctrl+B`), Back (`‹`), Forward (`›`), Reload/Stop (`↻`).
   - Center: Focused URL / search bar (`Ctrl+L`) showing HTTPS lock icon and domain/URL; expands inline on focus with instant autocomplete from open tabs, bookmarks, and history. Typing a URL navigates directly; typing search terms queries the configured default search engine (default: Google; configurable to DuckDuckGo/Brave/Bing).
   - Right: Adblock Shield pill (`🛡 <count>`), Split View toggle (`◫`), live RAM pill (`152 MB`), Menu/Downloads icon, and minimal window controls (`─`, `☐`, `✕`). Empty bar areas act as the native window drag handle.

2. **Minimal Left Icon Rail (User-Controlled Expand/Collapse):**
   - **Strictly user-controlled:** Starts collapsed at **~48 px** (favicons + thin active left accent bar + dimmed sleeping state + audio/pin badges). Expands to **~190 px** (full tab titles, close `×`, workspace names) **only** when the user clicks `◧` or presses `Ctrl+B` — never auto-bouncing on mouse hover.
   - **Scrollable Multi-Tab List:** Unlimited tabs, `+` New Tab, middle-click or `×` close, drag-to-reorder, and right-click context menu (Sabitle / Uyutmadan Koru, Şimdi Uyut, Çalışma Alanına Taşı, Yan Yana Aç (Split View), Çoğalt, Kapat).
   - **Instant Hover Page Preview Popover:** Hovering any tab icon/row immediately opens a lightweight transient floating preview card right next to the tab (above the WebView2 viewport) showing:
     - Cached page thumbnail (~240×140 JPEG/WebP, ~15–30 KB), captured via WebView2 `CapturePreview` when leaving a tab or right before sleep.
     - Full page title, domain, and status badge (`Aktif`, `Ses Açık`, `Korumalı`, or `Uykuda · 0 MB`).
     - Hovering a sleeping tab shows its cached thumbnail immediately **without waking the tab or spending renderer RAM**.
   - **Bottom Workspace Switcher + Settings:** Compact pills for workspaces (default: `Genel`, `Video / Flow`, `Oyun`; user can add, rename, or delete workspaces) and the Settings gear button.

3. **Inset Rounded Web Canvas (100% Unobstructed):**
   - Sits directly inside the Top Bar and Left Rail with a subtle **6 px themed frame margin** and softly rounded visual corners (`~8 px`) for a clean Zen Browser / Arc finish (using WebView2 bounds + subtle corner frame mask, never blocking clicks on page edges).
   - **Fullscreen & Game Focus:** When any page enters HTML5 Fullscreen (`ContainsFullScreenElementChanged` — e.g., Unity WebGL, YouTube) or user presses `F11`, Top Bar, Left Rail, and the 6 px frame margin vanish completely for true 100% borderless fullscreen. Exiting (`Esc` or page exit) restores the frame cleanly.

4. **Quick Popovers (Transient Owned Overlays):**
   - **Shield (`🛡`) Popover:** Current tab blocked count, session total, and one-click **"Bu sitede reklam engelleyiciyi duraklat / etkinleştir"** toggle.
   - **RAM (`152 MB`) Popover:** Active vs. sleeping tab counts, total process-tree RAM, and one-click **"Tüm Pasif Sekmeleri Uyut"**.
   - **Menu / Settings Drawer:** Bookmarks, History, Downloads, New Private Window (`Ctrl+Shift+N`), DevTools (`F12`), and Settings (8-theme live picker, search engine, auto-sleep timeout, never-sleep domain list, adblock filter list refresh).

### 4.2 Multi-Tab Power Features: Split View & Workspaces
- **Split View (Side-by-Side 2 Tabs):**
  - Toggled via Top Bar `◫` button, tab context menu ("Yan Yana Aç"), or `Ctrl+Shift+S`.
  - Divides the Inset Web Canvas horizontally into **Left** and **Right** panes (50/50 default) separated by a thin 6 px draggable resize divider (30%–70% range).
  - Clicking either pane focuses it (subtle accent top highlight; Top Bar URL, Back/Forward, Shield, and `Ctrl+F` act on the focused pane).
  - Turning off Split View keeps both tabs open and returns the focused tab to full single-pane width.
- **Workspaces (Tab Groups with Auto-Sleep):**
  - Each workspace holds its own ordered tab list and optional Split View pairing.
  - Switching workspaces hides the previous workspace's WebViews, immediately switches them to WebView2's `LOW` memory target, and after a **45-second safety grace period** *(builder call — see §5.4)* unloads all unprotected, silent tabs to 0 MB (capturing preview thumbnails first).
  - Audio-playing tabs (e.g., Spotify in another workspace) stay alive in the background with a subtle audio indicator on their workspace pill so playback never interrupts.

### 4.3 Built-In UI/UX Pro Themes (All 8 Included)
All 8 curated themes are included in Settings and switch live without restarting (default: **1. OLED Karbon & Zümrüt**):

| # | Theme Name | Mode | Base / Surface | Accent | Style Character |
|---|---|---|---|---|---|
| 1 | **OLED Karbon & Zümrüt** *(default)* | Dark | `#020617` / `#0A0F1D` | `#22C55E` | Deep OLED black, crisp borders |
| 2 | **Gece Kalkanı (Midnight Navy)** | Dark | `#0F172A` / `#131D33` | `#38BDF8` | Technical midnight navy & ice blue |
| 3 | **Buzlu Cam (Mica Glass)** | Glass Dark | `#111827CC` / `#181F30AD` | `#A78BFA` | Windows 11 Mica/Acrylic translucent chrome |
| 4 | **Stüdyo Kömürü & Mor** | Dark | `#1C1917` / `#211E1C` | `#A78BFA` | Warm stone charcoal & creative violet |
| 5 | **Gece İndigo & Kor** | Dark | `#0F0F23` / `#15152C` | `#FB923C` | Deep cinematic indigo & warm ember |
| 6 | **Sıcak Grafit & Kehribar** | Dark | `#141312` / `#191816` | `#FBBF24` | Eye-friendly warm graphite & amber, pill URL bar |
| 7 | **İskandinav Ferahlık** | Light | `#F0FDFA` / `#F7FEFC` | `#0D9488` | Crisp Nordic mint-white & focus teal |
| 8 | **İsviçre Monokrom & Altın** | Light | `#FFFFFF` / `#FAFAFA` | `#A16207` | Architectural monochrome, sharp 5 px radii |

**Typography & Iconography:** `Inter` (UI text, Segoe UI fallback) + `JetBrains Mono` (RAM/counts/technical metadata), uniform 1.8 px stroke vector SVG icons only (zero emojis as structural controls), WCAG >= 4.5:1 text contrast across all 8 themes.

### 4.4 Keyboard Shortcuts (Core)
- `Ctrl+T` New tab · `Ctrl+W` Close tab · `Ctrl+Shift+T` Reopen last closed tab
- `Ctrl+Tab` / `Ctrl+Shift+Tab` Cycle tabs · `Ctrl+1..9` Jump to tab
- `Ctrl+L` Focus Top Bar URL/search input · `Ctrl+B` Toggle Left Rail expand/collapse
- `Ctrl+Shift+S` Toggle Split View · `Ctrl+F` Find in page · `Ctrl+R` / `F5` Reload
- `Ctrl+Plus` / `Ctrl+Minus` / `Ctrl+0` Zoom · `Ctrl+Shift+N` Private window
- `F11` Fullscreen focus mode · `F12` Open WebView2 DevTools

---

## 5. Technical Architecture & Builder Calls

### 5.1 Windowing & Transient Overlays (Zero Drag Lag, Zero Airspace Bugs)
- **Single Main Frameless Win32 Window (`HWND`):** Paints the 36 px Top Bar, 48/190 px Left Rail, and 6 px inset frame natively in Rust, while hosting 1 (single mode) or 2 (Split View) child WebView2 HWNDs inside the exact non-overlapping viewport rectangle(s). Supports native Windows Snap, Aero resize edges, and minimize/maximize/fullscreen transitions with zero overlay drift during window drags.
- **Transient Owned Popup HWNDs (`WS_POPUP | WS_EX_TOOLWINDOW`, owned by Main HWND):** Used **only** for elements that must float above WebView2 on demand:
  1. **Tab Hover Preview Popover HWND** (shown on tab hover, hidden immediately on mouse leave)
  2. **Quick Popover / Drawer HWND** (URL autocomplete dropdown, Shield popover, RAM popover, Tab context menu, Settings/Bookmarks/History/Downloads panel)
- Owned top-level popups are composited by Windows DWM directly above child WebView2 HWNDs (zero airspace clipping), use Windows 11 rounded corners (`DWMWA_WINDOW_CORNER_PREFERENCE`), and consume **0% idle CPU** when hidden.
- **Resource Budget:** Total Rust UI chrome memory target is **< 25 MB** with **0% idle CPU** when nothing is animating.

### 5.2 Shared WebView2 Environment, Private Mode & Google Compatibility
- **Single Normal Window + Profile Environment:** One shared `CoreWebView2Environment` rooted at `%LOCALAPPDATA%\AnvilBrowser\Profiles\Default\WebView2` so all live tabs share one browser/GPU process pool and persist cookies, Google login sessions, and Unity `IndexedDB` game saves.
- **Private Windows (`Ctrl+Shift+N`):** Spawn a separate window instance backed by WebView2's native `IsInPrivateModeEnabled(true)` so private browsing leaves zero history, cookies, or disk artifacts.
- **Google Auth & Flow Hygiene:** Keep default desktop Edge/Chromium User-Agent and `Sec-CH-UA` headers completely unmodified; never set automation flags; handle `NewWindowRequested` with WebView2 deferral + `SetNewWindow` so Google OAuth popups preserve `window.opener` and complete login seamlessly.

### 5.3 Full-Protection Ad & Tracker Blocker (`adblock-rust`)
1. **Network Layer:** Brave's `adblock` crate compiled with a cached binary snapshot of EasyList + EasyPrivacy for fast (<50 ms) cold startup, hooked into `CoreWebView2::add_WebResourceRequested` on every tab. Blocked requests get immediate empty/canceled responses and increment the tab's shield counter.
2. **Cosmetic CSS Hiding & YouTube Ad Mitigation:** On navigation (`NavigationStarting` / `DocumentCreated`), Rust queries `adblock-rust`'s cosmetic rules for the page hostname and injects a clean `<style>` sheet to collapse empty ad containers on news/article sites, plus lightweight YouTube ad-mitigation scriptlets (handling SPA route changes on `youtube.com`).
3. **Compatibility Guard & One-Click Bypass:** Curated safe-list protecting `accounts.google.com` and Google Labs/Flow core API endpoints from accidental privacy-filter breakage, plus per-site pause/resume persisted in `settings.json` (reloading the tab cleanly when toggled).
4. **Filter Updates:** Bundled initial EasyList/EasyPrivacy snapshot works offline on first run; Settings includes a one-click filter list update button.

### 5.4 Tab Lifecycle, Sleep Protection & Restoration Fidelity *(Includes Builder Calls)*
Each tab transitions between:
- **`Active`**: WebView2 attached & visible, memory target `NORMAL`.
- **`BackgroundLive`**: WebView2 hidden, memory target lowered via `ICoreWebView2_19::SetMemoryUsageTargetLevel(LOW)`.
- **`Sleeping`**: Before calling WebView2 `Close()`, AnvilBrowser captures a ~240×140 JPEG/WebP preview thumbnail (`CapturePreview`) plus scroll offset and zoom level, then drops the WebView2 COM reference (**0 MB renderer RAM**).

**Protection Rules (never auto-slept):**
- Visible tab(s) in Single View or either pane of Split View.
- Any tab where WebView2 reports `IsDocumentPlayingAudio() == true`.
- Any tab manually pinned/protected by the user.
- Any tab with an active in-progress download.
- **[Builder Call — Silent Long-Running Work Protection]:** Curated default **"Asla Uyutma" domain allowlist** (including `labs.google` for Google Flow, editable in Settings) protects silent long-running generations/uploads from ever being killed, AND switching workspaces uses a **45-second grace period** (dropping to WebView2 `LOW` memory immediately, unloading to 0 MB after 45 s if you don't switch back; manual "Şimdi Uyut" remains instant).

**Restoration Fidelity:**
- **[Builder Call — Sleep/Wake History & Scroll Preservation]:** Rust maintains a lightweight per-tab navigation stack (`Vec<String>` + cursor, < 1 KB/tab) and captures `window.scrollY` + zoom factor right before sleeping. When waking a sleeping tab (or restoring after browser restart), AnvilBrowser navigates to the current URL, restores zoom and scroll position on `NavigationCompleted`, and intercepts Back/Forward when WebView2's fresh native stack is empty so browsing history feels seamless across sleep/wake.

**Honest RAM Monitor:**
- Sums the main Rust process plus all WebView2 child processes spawned under AnvilBrowser's `CoreWebView2Environment` (`BrowserProcessId` + child process tree via Win32 `K32GetProcessMemoryInfo` Private Working Set), updated every 2–3 seconds while visible.

### 5.5 Local Persistence (`%LOCALAPPDATA%\AnvilBrowser\`)
- `settings.json` — active theme ID (1–8), default search engine, auto-sleep timeout (default 10 min), workspace sleep grace period (default 45 s), sidebar expanded state, adblock enabled + paused domains, never-sleep domains (default includes `labs.google`).
- `session.json` — workspaces, tab lists (URL, per-tab history stack, title, favicon path, scroll/zoom, pinned flag, sleeping state), and Split View pairing. On cold start, only active pane tab(s) instantiate WebView2 immediately; all other restored tabs start in `Sleeping` state for fast low-RAM startup.
- `browser.db` (SQLite via bundled `rusqlite`) — bookmarks, browsing history (searchable from URL bar), and download log.
- `cache/previews/` & `cache/favicons/` — small cached thumbnails (~20 KB each) and favicons, garbage-collected on tab close.
- `filters/` — EasyList + EasyPrivacy rules and serialized `adblock-rust` engine snapshot.

---

## 6. Verification Criteria (Before Calling v1 Complete)

1. **Cold start & idle resource test:** Restored session starts with non-active tabs sleeping; Rust chrome uses < 25 MB RAM and 0% idle CPU.
2. **Real RAM drop & seamless wake test:** Opening 10 heavy tabs and sleeping inactive tabs measurably drops total reported + Task Manager RAM; hovering sleeping tabs shows cached previews without waking them; waking a tab restores scroll position and Back/Forward navigation.
3. **Adblock test:** Ads/trackers on news sites are blocked and empty containers hidden; YouTube ads are mitigated; pausing per-site via Shield reloads cleanly without blocking.
4. **Google Sign-In & Google Flow test:** `accounts.google.com` login (including OAuth popups) completes without "insecure browser" errors; Google Flow loads, uploads/downloads files, and is never auto-slept mid-generation.
5. **Unity WebGL & DRM media test:** A Unity WebGL browser game plays smoothly at 60 FPS with working HTML5 Fullscreen (hiding top bar, rail, and 6 px frame) and Pointer Lock; YouTube and Spotify Web play audio/video without codec or DRM errors, and audio tabs stay alive across workspace switches.
6. **N1 UI, Split View, Workspaces & Themes test:** Zero web controls occluded on YouTube/Spotify/Google Flow; all 8 themes switch live; Left Rail expands/collapses only on user action; Split View resizes and focuses both panes; transient hover previews and popovers never clip behind WebView2.

---

## 7. Left to the Builder

- Exact Rust crate versions and Cargo module structure.
- Exact 2D painting backend for the main window chrome and transient popup HWNDs (`Direct2D` + `DirectWrite` vs. `tiny-skia` + `cosmic-text` + `resvg`) and native text input integration for the URL bar, subject to: < 25 MB chrome RAM, 0% idle CPU, crisp HiDPI scaling, full Turkish keyboard/IME support, and clean vector SVG rendering.
- Exact animation curve timings (respecting Windows reduced-motion settings).
- Exact initial packaging/download mechanism for EasyList/EasyPrivacy filter snapshots so first run works immediately.
