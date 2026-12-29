# AnvilBrowser Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build `AnvilBrowser`, a low-resource daily-use Windows desktop browser in Rust powered by Windows Evergreen WebView2, with N1 Zen Precision zero-occlusion chrome, Split View, Workspaces, real tab unloading with instant hover previews, full-protection native Rust adblocking, and 8 built-in UI/UX Pro themes.

**Architecture:** A single frameless Win32 main window (`windows` 0.62) paints the non-overlapping 36 px Top Bar, 48/190 px user-controlled Left Rail, and 6 px inset rounded frame natively in Rust (`tiny-skia` + `cosmic-text` + `resvg`), hosting 1 or 2 child WebView2 HWNDs (`webview2-com` 0.39) inside the exact viewport rectangle(s). Transient floating elements (Tab Hover Page Preview, Shield/RAM/Menu/Autocomplete popovers, Settings drawer) render as owned borderless Win32 popup HWNDs (`WS_POPUP | WS_EX_TOOLWINDOW`) composited cleanly above WebView2 by Windows DWM, while `adblock-rust` handles network/cosmetic/YouTube ad filtering and `rusqlite` persists bookmarks, history, and downloads.

**Tech Stack:** Rust (`rustc 1.100.1`, target `x86_64-pc-windows-gnu`, `gcc`), `windows = "0.62"`, `windows-core = "0.62"`, `webview2-com = "0.39"`, `adblock = "0.13"`, `rusqlite = "0.44"` (`bundled`), `serde` / `serde_json`, `tiny-skia = "0.12"`, `cosmic-text = "0.19"`, `resvg = "0.51"`, `image = "0.25"` (JPEG/WebP preview resizing), `url = "2"`.

**Spec:** `c:\Users\Bilgi_Islem_2\Documents\Antigravity\AnvilBrowser\docs\superpowers\specs\2026-12-29-anvil-browser-design.md`

## Global Constraints

- **Target & Toolchain:** Windows 10/11 `x86_64`, Rust `1.100+` (`x86_64-pc-windows-gnu`). `build.rs` MUST locate `WebView2Loader.dll` from `webview2-com-sys` and copy it next to the built `.exe` so runtime loading works out of the box on `windows-gnu`.
- **Resource Budget:** Total Rust UI chrome memory < 25 MB, 0% idle CPU when nothing is animating; never spawn extra WebView2 processes for browser UI chrome.
- **Zero Occlusion (N1 Zen Precision):** Top Bar (~36 px), Left Rail (~48 px collapsed / ~190 px expanded, user-controlled via `◧` or `Ctrl+B`), and 6 px inset canvas never overlap WebView2 bounds in normal mode; HTML5 Fullscreen / `F11` hides all chrome to 0 px.
- **Visual & Accessibility:** All 8 curated UI/UX Pro themes live-switchable in Settings (default: Theme 1 `OLED Karbon & Zümrüt`); crisp 1.8 px-stroke vector SVG icons only (zero emojis as structural controls); `Inter` (Segoe UI fallback) + `JetBrains Mono` (Consolas fallback); >= 4.5:1 WCAG text contrast across all 8 themes.
- **Google & Game Compatibility:** Never modify WebView2's default desktop Edge/Chromium User-Agent or `Sec-CH-UA` headers; never pass automation flags; preserve `window.opener` via `NewWindowRequested` deferral for Google OAuth popups; protect `labs.google` in the default never-sleep allowlist.
- **Window Scope (v1):** Single normal main window (with Split View + Workspaces) + `Ctrl+Shift+N` isolated `InPrivate` windows + OAuth popups. No `Ctrl+N` multi-normal-window or Windows default-browser protocol registration in v1.
- **Persistence Root:** `%LOCALAPPDATA%\AnvilBrowser\` (`settings.json`, `session.json`, `browser.db`, `Profiles\Default\WebView2`, `cache\previews\`, `cache\favicons\`, `filters\`).

## Review Focus

1. **Turkish UTF-8 search queries, `localhost:PORT`, and unsafe URL schemes in the omnibox:** Turkish phrases (`"şekerleme tarifi"`) must UTF-8 percent-encode to the search engine, `localhost:3000` must navigate as `http://localhost:3000/`, and `javascript:` / `vbscript:` entered directly in the URL bar must be rejected or treated as search (pinned in Task 2).
2. **Closing the last tab in a workspace or closing one pane of Split View:** Closing the last tab in a workspace must automatically spawn a fresh New Tab (never leaving an empty tab vector or invalid active index), and closing a Split View pane must cleanly exit Split View with the surviving tab focused (pinned in Task 3).
3. **Late protection during the 45-second workspace sleep grace period:** If a background tab starts playing audio, becomes pinned, starts a download, or navigates to `labs.google` *after* leaving its workspace but *before* the 45 s timer expires, expiry must re-check protection rules and veto unloading (pinned in Task 4).
4. **Adblock false-positives on Google OAuth / Google Flow & per-site pause parity:** Requests to `accounts.google.com`, `labs.google`, `aisandbox-pa.googleapis.com`, and `googleusercontent.com` must never be blocked by EasyPrivacy, and pausing adblock for a domain must disable both network blocking and cosmetic/YouTube script injection (pinned in Task 5).
5. **Extreme window dimensions & HiDPI scaling (e.g., 150% DPI, narrow 500 px snapped window with expanded 190 px rail + Split View):** Layout calculation must clamp pane widths/heights safely (>= 0, never overlapping Top Bar or Left Rail) so WebView2 `SetBounds` never receives negative or inverted rectangles (pinned in Task 6).

---

## File Structure

- `Cargo.toml`, `build.rs`, `.gitignore` — Crate manifest, GNU `WebView2Loader.dll` copy script, git ignore rules.
- `assets/icons/*.svg` — 18 crisp 1.8 px-stroke vector SVG icons.
- `assets/filters/default_rules.txt` — Baseline bundled EasyList/EasyPrivacy + cosmetic + YouTube mitigation rules.
- `src/lib.rs` — Module exports for unit/integration tests.
- `src/main.rs` — App entrypoint, Win32 COM initialization, normal + private window startup.
- `src/theme.rs` — 8 UI/UX Pro themes, RGBA tokens, WCAG contrast ratio math.
- `src/config.rs` — `AppPaths`, `Settings`, `SearchEngine`, JSON load/save.
- `src/url_input.rs` — Omnibox parser (URL vs search, scheme validation, domain extraction).
- `src/storage.rs` — SQLite `browser.db` (bookmarks, history, downloads, omnibox autocomplete).
- `src/session.rs` — Workspaces, Tabs, Split View state, per-tab Back/Forward history stack, `session.json` persistence.
- `src/lifecycle.rs` — Tab sleep state machine (`Active`, `BackgroundLive`, `Sleeping`), protection rules, 45 s grace queue.
- `src/adblock_engine.rs` — `adblock-rust` engine wrapper, snapshot serialization, cosmetic CSS & YouTube mitigation, Google safe-list, per-site pause.
- `src/memory.rs` — Win32 process-tree Private Working Set memory aggregator.
- `src/ui/layout.rs` — Pure-math N1 Zen Precision geometry, DPI scaling, Split View divider clamping, hit-testing.
- `src/ui/icons.rs` — Embedded SVG catalog + `resvg` dynamic theme-tinted RGBA icon cache.
- `src/ui/renderer.rs` — `tiny-skia` + `cosmic-text` painter for Top Bar, Left Rail, 6 px rounded canvas frame, Split View divider.
- `src/ui/popups.rs` — Owned borderless Win32 popup HWNDs (Tab Hover Preview Card, Shield/RAM/Menu/Autocomplete/Tab Context popovers, Settings/Library drawer).
- `src/platform/webview.rs` — Shared `CoreWebView2Environment` (Normal & `InPrivate`), per-tab controller lifecycle, `WebResourceRequested`, `CapturePreview`, `ContainsFullScreenElementChanged`, `NewWindowRequested` OAuth deferral, scroll/zoom/find/DevTools.
- `src/platform/window.rs` — Frameless Win32 main HWND, Aero Snap/resize/drag, `WM_PAINT` blit, native themed URL `EDIT` control, Split View drag, keyboard shortcuts, Win32 message loop.

---

### Task 1: Project Scaffolding, `windows-gnu` Build Setup & 8 UI/UX Pro Themes

**Files:**
- Create: `AnvilBrowser/.gitignore`
- Create: `AnvilBrowser/Cargo.toml`
- Create: `AnvilBrowser/build.rs`
- Create: `AnvilBrowser/src/lib.rs`
- Create: `AnvilBrowser/src/theme.rs`
- Test: `AnvilBrowser/src/theme.rs` (inline `#[cfg(test)]`)

**Interfaces:**
- Consumes: none
- Produces:
  - `pub struct Color { pub r: u8, pub g: u8, pub b: u8, pub a: u8 }`
  - `pub enum ThemeId { OledCarbon, MidnightShield, FrostedGlass, StudioCanvas, IndigoEmber, GraphiteAmber, NordicTeal, SwissMono }`
  - `pub struct ThemeTokens { pub id: ThemeId, pub name: &'static str, pub is_dark: bool, pub uses_mica: bool, pub bg: Color, pub surface: Color, pub fg: Color, pub muted_fg: Color, pub border: Color, pub input_bg: Color, pub hover: Color, pub tab_active: Color, pub accent: Color, pub accent_soft: Color, pub accent_border: Color, pub pop_bg: Color, pub pop_border: Color, pub url_radius: f32, pub ctrl_radius: f32, pub canvas_radius: f32 }`
  - `pub fn all_themes() -> &'static [ThemeTokens]`
  - `pub fn theme_by_id(id: ThemeId) -> &'static ThemeTokens`
  - `pub fn contrast_ratio(fg: Color, bg: Color) -> f32`

- [ ] **Step 1: Initialize git repo and create `Cargo.toml`, `.gitignore`, `build.rs`, `src/lib.rs`**

Run `git init` in `c:\Users\Bilgi_Islem_2\Documents\Antigravity\AnvilBrowser`.
Create `.gitignore` ignoring `/target`, `*.pdb`, `.superpowers/`.
Create `Cargo.toml` with package name `anvil-browser`, edition `2021`, and dependencies:
`serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`, `url = "2"`, `rusqlite = { version = "0.44", features = ["bundled"] }`, `adblock = "0.13"`, `tiny-skia = "0.12"`, `cosmic-text = "0.19"`, `resvg = "0.51"`, `image = { version = "0.25", default-features = false, features = ["jpeg", "png", "webp"] }`, `ureq = "3"`, and under `[target.'cfg(windows)'.dependencies]`: `webview2-com = "0.39"`, `windows-core = "0.62"`, `windows = { version = "0.62", features = ["Win32_Foundation", "Win32_Graphics_Dwm", "Win32_Graphics_Gdi", "Win32_System_Com", "Win32_System_Diagnostics_ToolHelp", "Win32_System_LibraryLoader", "Win32_System_ProcessStatus", "Win32_System_Threading", "Win32_UI_Controls", "Win32_UI_HiDpi", "Win32_UI_Input_KeyboardAndMouse", "Win32_UI_Shell", "Win32_UI_WindowsAndMessaging"] }`.
*(If Cargo resolves an older minor for `rusqlite` or `ureq` on `windows-gnu`, pin the exact compiling version cleanly.)*
Create `build.rs` that checks `CARGO_CFG_TARGET_ENV == "gnu"`, searches `OUT_DIR` / Cargo registry (`DEP_WEBVIEW2_COM_SYS_*` or `webview2-com-sys` build outputs) for `x64/WebView2Loader.dll`, and copies it to `target/<profile>/WebView2Loader.dll` (and emits `cargo:rerun-if-changed=build.rs`).

- [ ] **Step 2: Write the failing tests for all 8 themes in `src/theme.rs`**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_eight_themes_exist_with_unique_ids_and_default_is_oled() {
        let themes = all_themes();
        assert_eq!(themes.len(), 8);
        assert_eq!(ThemeId::default(), ThemeId::OledCarbon);
        assert_eq!(theme_by_id(ThemeId::OledCarbon).accent, Color::hex(0x22C55E));
        assert_eq!(theme_by_id(ThemeId::SwissMono).ctrl_radius, 5.0);
        assert!(theme_by_id(ThemeId::FrostedGlass).uses_mica);
    }

    #[test]
    fn every_theme_meets_wcag_aa_text_contrast() {
        for t in all_themes() {
            let fg_on_surface = contrast_ratio(t.fg, t.surface.opaque_over(t.bg));
            let fg_on_input = contrast_ratio(t.fg, t.input_bg.opaque_over(t.bg));
            let muted_on_surface = contrast_ratio(t.muted_fg, t.surface.opaque_over(t.bg));
            assert!(fg_on_surface >= 4.5, "{} fg/surface contrast {:.2} < 4.5", t.name, fg_on_surface);
            assert!(fg_on_input >= 4.5, "{} fg/input contrast {:.2} < 4.5", t.name, fg_on_input);
            assert!(muted_on_surface >= 4.5, "{} muted/surface contrast {:.2} < 4.5", t.name, muted_on_surface);
        }
    }
}
```

- [ ] **Step 3: Run test to verify it fails**

Run: `cargo test --lib theme`
Expected: FAIL because `theme` module functions/types are not yet implemented.

- [ ] **Step 4: Implement `src/theme.rs` with all 8 UI/UX Pro themes and WCAG contrast math**

Implement `Color` (`hex`, `rgba`, `opaque_over`, relative luminance), `ThemeId` (`Serialize`/`Deserialize`/`Default`), `ThemeTokens`, `all_themes()`, `theme_by_id()`, and `contrast_ratio()` using the exact hex palettes from Spec §4.3 (`OLED Karbon & Zümrüt`, `Gece Kalkanı`, `Buzlu Cam`, `Stüdyo Kömürü & Mor`, `Gece İndigo & Kor`, `Sıcak Grafit & Kehribar`, `İskandinav Ferahlık`, `İsviçre Monokrom & Altın`). Export `pub mod theme;` from `src/lib.rs`.

- [ ] **Step 5: Run tests and verify build passes**

Run: `cargo test --lib theme`
Expected: PASS (all 2 tests green, dependencies compiled cleanly on `x86_64-pc-windows-gnu`).

- [ ] **Step 6: Commit**

```bash
git add .gitignore Cargo.toml build.rs src/lib.rs src/theme.rs docs/superpowers/specs/2026-12-29-anvil-browser-design.md
git commit -m "chore: scaffold AnvilBrowser crate and add 8 UI/UX Pro themes"
```

---

### Task 2: Config Persistence, Omnibox URL Normalization & SQLite Storage

**Files:**
- Create: `AnvilBrowser/src/config.rs`
- Create: `AnvilBrowser/src/url_input.rs`
- Create: `AnvilBrowser/src/storage.rs`
- Modify: `AnvilBrowser/src/lib.rs`

**Interfaces:**
- Consumes: `crate::theme::ThemeId`
- Produces:
  - `config::AppPaths` (`from_base(root: PathBuf)`, `default_windows() -> AppPaths`, accessors for `settings_file`, `session_file`, `db_file`, `webview_profile_dir`, `previews_dir`, `favicons_dir`, `filters_dir`)
  - `config::SearchEngine` (`Google`, `DuckDuckGo`, `Brave`, `Bing`, `pub fn search_url(&self, query: &str) -> String`)
  - `config::Settings` (`theme: ThemeId`, `search_engine: SearchEngine`, `auto_sleep_minutes: u32` [default 10], `workspace_grace_seconds: u32` [default 45], `sidebar_expanded: bool` [default false], `adblock_enabled: bool` [default true], `adblock_paused_domains: BTreeSet<String>`, `never_sleep_domains: BTreeSet<String>` [default includes `"labs.google"`], `load(path)` / `save(path)`)
  - `url_input::resolve_omnibox(raw: &str, engine: SearchEngine) -> String`
  - `url_input::extract_domain(url_str: &str) -> Option<String>`
  - `storage::BrowserDb` (`open(path: &Path)`, `open_in_memory()`, `add_history(url, title)`, `search_history(query, limit) -> Vec<HistoryEntry>`, `add_bookmark(url, title)`, `remove_bookmark(url)`, `list_bookmarks() -> Vec<Bookmark>`, `is_bookmarked(url) -> bool`, `record_download(url, filename, dest_path, status)`, `list_downloads(limit) -> Vec<DownloadEntry>`, `autocomplete(query, limit) -> Vec<AutocompleteItem>`)

- [ ] **Step 1: Write failing tests in `src/url_input.rs`, `src/config.rs`, and `src/storage.rs`**

Include Review Focus #1 test in `src/url_input.rs`:
```rust
#[test]
fn omnibox_handles_urls_localhost_turkish_search_and_blocks_unsafe_schemes() {
    assert_eq!(resolve_omnibox("youtube.com", SearchEngine::Google), "https://youtube.com/");
    assert_eq!(resolve_omnibox("localhost:3000/app", SearchEngine::Google), "http://localhost:3000/app");
    assert_eq!(resolve_omnibox("127.0.0.1:8080", SearchEngine::Google), "http://127.0.0.1:8080/");
    let tr = resolve_omnibox("şekerleme tarifi", SearchEngine::Google);
    assert!(tr.starts_with("https://www.google.com/search?q="));
    assert!(tr.contains("%C5%9Fekerleme"));
    let js = resolve_omnibox("javascript:alert(1)", SearchEngine::Google);
    assert!(js.starts_with("https://www.google.com/search?q="));
    assert_eq!(extract_domain("https://labs.google/fx/tools/flow"), Some("labs.google".to_string()));
}
```
Add round-trip tests in `src/config.rs` verifying `Settings::default()` contains `"labs.google"` in `never_sleep_domains`, `auto_sleep_minutes == 10`, `workspace_grace_seconds == 45`, and atomic save/load round-trip in a temp directory.
Add tests in `src/storage.rs` using `BrowserDb::open_in_memory()` verifying bookmark add/is_bookmarked/remove, history dedup/visit_count increment, download logging, and `autocomplete("flow", 5)` ranking bookmarks + history matches.

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --lib config url_input storage`
Expected: FAIL (modules do not exist).

- [ ] **Step 3: Implement `src/config.rs`, `src/url_input.rs`, and `src/storage.rs`**

- `config.rs`: Write JSON atomically (`write temp -> rename`) and create parent directories via `AppPaths::ensure_dirs()`.
- `url_input.rs`: Allow `http`, `https`, `about` explicitly; detect `localhost[:port]` / IPv4 as `http://`; detect bare domains (`foo.bar/baz` without spaces) as `https://`; route anything with spaces, unknown schemes (`javascript:`, `vbscript:`), or plain words to `engine.search_url()` with UTF-8 percent-encoding.
- `storage.rs`: Initialize SQLite tables (`bookmarks`, `history`, `downloads`) with `CREATE TABLE IF NOT EXISTS` and WAL journal mode.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --lib config url_input storage`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/lib.rs src/config.rs src/url_input.rs src/storage.rs
git commit -m "feat: add settings persistence, omnibox URL resolver, and SQLite browser storage"
```

---

### Task 3: Workspaces, Multi-Tab State, Split View & Per-Tab History Stack

**Files:**
- Create: `AnvilBrowser/src/session.rs`
- Modify: `AnvilBrowser/src/lib.rs`

**Interfaces:**
- Consumes: none
- Produces:
  - `pub type TabId = u64; pub type WorkspaceId = u64;`
  - `pub enum TabLifecycleState { Active, BackgroundLive, Sleeping }`
  - `pub struct NavHistory { pub entries: Vec<String>, pub index: usize }` (`push_url`, `can_go_back`, `can_go_forward`, `go_back -> Option<&str>`, `go_forward -> Option<&str>`, `current -> &str`)
  - `pub struct TabState { pub id: TabId, pub url: String, pub title: String, pub history: NavHistory, pub pinned: bool, pub playing_audio: bool, pub active_download: bool, pub blocked_count: u32, pub scroll_y: f64, pub zoom_factor: f64, pub preview_path: Option<String>, pub lifecycle: TabLifecycleState, pub last_active_epoch_ms: u64 }`
  - `pub struct SplitState { pub left: TabId, pub right: TabId, pub ratio: f32, pub focused: SplitPane }`
  - `pub struct Workspace { pub id: WorkspaceId, pub name: String, pub badge: String, pub tabs: Vec<TabState>, pub active_tab: TabId, pub split: Option<SplitState> }`
  - `pub struct BrowserSession` (`new_default(now_ms)`, `open_tab(url, now_ms) -> TabId`, `close_tab(tab_id, now_ms) -> ClosedTabInfo`, `reopen_closed_tab(now_ms) -> Option<TabId>`, `activate_tab(tab_id, now_ms)`, `toggle_pin(tab_id)`, `reorder_tab(from, to)`, `toggle_split_view(now_ms)`, `set_split_ratio(ratio: f32)`, `focus_split_pane(pane)`, `switch_workspace(ws_id, now_ms) -> Vec<TabId>` [returns previous workspace live tab IDs], `add_workspace(name, now_ms)`, `rename_workspace(ws_id, name)`, `delete_workspace(ws_id, now_ms)`, `move_tab_to_workspace(tab_id, target_ws)`, `visible_tab_ids() -> Vec<TabId>`, `save(path)` / `load_cold_start(path, now_ms)`)

- [ ] **Step 1: Write failing tests in `src/session.rs`**

Include Review Focus #2 tests plus core behavior tests:
```rust
#[test]
fn closing_last_tab_spawns_fresh_new_tab_and_split_close_collapses_cleanly() {
    let mut s = BrowserSession::new_default(1000);
    let only_tab = s.active_workspace().active_tab;
    s.close_tab(only_tab, 2000);
    assert_eq!(s.active_workspace().tabs.len(), 1);
    assert_ne!(s.active_workspace().active_tab, only_tab);

    let t1 = s.active_workspace().active_tab;
    let t2 = s.open_tab("https://labs.google/fx/tools/flow", 3000);
    s.toggle_split_view(3100);
    assert!(s.active_workspace().split.is_some());
    s.set_split_ratio(0.10);
    assert!((s.active_workspace().split.as_ref().unwrap().ratio - 0.30).abs() < 0.001);
    s.close_tab(t2, 3200);
    assert!(s.active_workspace().split.is_none());
    assert_eq!(s.active_workspace().active_tab, t1);
}

#[test]
fn nav_history_and_cold_start_put_non_visible_tabs_to_sleep() {
    let mut s = BrowserSession::new_default(1000);
    let t1 = s.active_workspace().active_tab;
    s.record_navigation(t1, "https://example.com", "Example");
    s.record_navigation(t1, "https://example.com/a", "A");
    assert_eq!(s.tab_mut(t1).unwrap().history.go_back(), Some("https://example.com"));
    let t2 = s.open_tab("https://youtube.com", 2000);
    let dir = std::env::temp_dir().join("anvil_session_test");
    let path = dir.join("session.json");
    s.save(&path).unwrap();
    let restored = BrowserSession::load_cold_start(&path, 5000).unwrap();
    assert_eq!(restored.tab(t2).unwrap().lifecycle, TabLifecycleState::Active);
    assert_eq!(restored.tab(t1).unwrap().lifecycle, TabLifecycleState::Sleeping);
    let _ = std::fs::remove_dir_all(&dir);
}
```
Also test default workspaces (`Genel`, `Video / Flow`, `Oyun`), `reopen_closed_tab`, `move_tab_to_workspace`, and `switch_workspace`.

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --lib session`
Expected: FAIL.

- [ ] **Step 3: Implement `src/session.rs`**

Clamp Split View ratio strictly to `0.30..=0.70`. On `load_cold_start`, mark only `visible_tab_ids()` of the active workspace as `Active` and every other tab as `Sleeping` so restored sessions boot with minimal RAM. Keep a bounded `closed_tabs` stack (max 25) for `Ctrl+Shift+T`.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test --lib session`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/lib.rs src/session.rs
git commit -m "feat: implement workspaces, multi-tab state, Split View, and session persistence"
```

---

### Task 4: Tab Sleep State Machine & Protection Rules

**Files:**
- Create: `AnvilBrowser/src/lifecycle.rs`
- Modify: `AnvilBrowser/src/lib.rs`

**Interfaces:**
- Consumes: `crate::session::{BrowserSession, TabId, TabLifecycleState, TabState}`, `crate::config::Settings`, `crate::url_input::extract_domain`
- Produces:
  - `pub struct SleepCoordinator` (`new()`, `schedule_workspace_grace(tab_ids: Vec<TabId>, now_ms: u64, grace_secs: u32)`, `cancel_grace(tab_id: TabId)`, `is_tab_protected(tab: &TabState, visible: &[TabId], settings: &Settings) -> bool`, `evaluate_due_sleeps(session: &BrowserSession, settings: &Settings, now_ms: u64) -> Vec<TabId>`, `sleep_all_inactive_now(session: &BrowserSession, settings: &Settings) -> Vec<TabId>`)

- [ ] **Step 1: Write failing tests in `src/lifecycle.rs`**

Include Review Focus #3 test plus protection rule tests:
```rust
#[test]
fn protection_rules_block_sleep_for_visible_audio_pinned_download_and_never_sleep_domains() {
    let settings = Settings::default(); // contains "labs.google"
    let mut s = BrowserSession::new_default(1000);
    let flow = s.open_tab("https://labs.google/fx/tools/flow", 1000);
    let audio = s.open_tab("https://open.spotify.com", 1000);
    s.tab_mut(audio).unwrap().playing_audio = true;
    let pinned = s.open_tab("https://play.unity.com", 1000);
    s.tab_mut(pinned).unwrap().pinned = true;
    let normal = s.open_tab("https://news.ycombinator.com", 1000);
    let active = s.open_tab("https://rust-lang.org", 1000);
    let mut coord = SleepCoordinator::new();
    let due = coord.evaluate_due_sleeps(&s, &settings, 1000 + 11 * 60 * 1000);
    assert_eq!(due, vec![normal]);
    assert!(!due.contains(&flow));
    assert!(!due.contains(&audio));
    assert!(!due.contains(&pinned));
    assert!(!due.contains(&active));
}

#[test]
fn workspace_grace_period_rechecks_protection_at_expiry() {
    let settings = Settings::default();
    let mut s = BrowserSession::new_default(1000);
    let t = s.open_tab("https://example.com", 1000);
    let ws2 = s.add_workspace("Video / Flow", 2000);
    let prev = s.switch_workspace(ws2, 2000);
    let mut coord = SleepCoordinator::new();
    coord.schedule_workspace_grace(prev, 2000, settings.workspace_grace_seconds);
    // Before 45s: nothing sleeps yet
    assert!(coord.evaluate_due_sleeps(&s, &settings, 2000 + 40_000).is_empty());
    // Tab starts playing audio at 42s -> must veto sleep at 46s
    s.tab_mut(t).unwrap().playing_audio = true;
    let due = coord.evaluate_due_sleeps(&s, &settings, 2000 + 46_000);
    assert!(!due.contains(&t));
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --lib lifecycle`
Expected: FAIL.

- [ ] **Step 3: Implement `src/lifecycle.rs`**

Domain allowlist matches exact domain or subdomain suffix (e.g., `labs.google` matches `labs.google` and `fx.labs.google`). Re-check `is_tab_protected` at grace expiration time and remove expired entries from the grace map cleanly. `sleep_all_inactive_now` returns all non-sleeping, non-protected tabs immediately.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test --lib lifecycle`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/lib.rs src/lifecycle.rs
git commit -m "feat: add tab sleep coordinator with protection rules and 45s workspace grace"
```

---

### Task 5: Full-Protection Ad & Tracker Blocker (`adblock-rust`)

**Files:**
- Create: `AnvilBrowser/assets/filters/default_rules.txt`
- Create: `AnvilBrowser/src/adblock_engine.rs`
- Modify: `AnvilBrowser/src/lib.rs`

**Interfaces:**
- Consumes: `crate::url_input::extract_domain`
- Produces:
  - `pub struct AdblockDecision { pub blocked: bool, pub matched_rule: Option<String> }`
  - `pub struct AdblockService` (`from_bundled_or_cache(filters_dir: &Path) -> Self`, `from_rules_for_test(rules: &[&str]) -> Self`, `check_request(&self, request_url: &str, page_url: &str, resource_type: &str, paused_domains: &BTreeSet<String>, enabled: bool) -> AdblockDecision`, `cosmetic_css_for_page(&self, page_url: &str, paused_domains: &BTreeSet<String>, enabled: bool) -> Option<String>`, `youtube_mitigation_script(&self, page_url: &str, paused_domains: &BTreeSet<String>, enabled: bool) -> Option<&'static str>`, `refresh_online_lists(&mut self, filters_dir: &Path) -> Result<usize, String>`)

- [ ] **Step 1: Write failing tests in `src/adblock_engine.rs`**

Include Review Focus #4 tests:
```rust
#[test]
fn blocks_ads_and_cosmetic_boxes_but_never_breaks_google_auth_or_flow() {
    let svc = AdblockService::from_rules_for_test(&[
        "||doubleclick.net^",
        "||google-analytics.com^",
        "||googleapis.com/analytics^",
        "news.example.com##.ad-banner-slot",
    ]);
    let paused = BTreeSet::new();
    assert!(svc.check_request("https://securepubads.g.doubleclick.net/gampad/ads", "https://news.example.com", "script", &paused, true).blocked);
    // Google Auth & Flow safe-list override
    assert!(!svc.check_request("https://accounts.google.com/v3/signin", "https://accounts.google.com", "xhr", &paused, true).blocked);
    assert!(!svc.check_request("https://aisandbox-pa.googleapis.com/v1/flow", "https://labs.google/fx/tools/flow", "fetch", &paused, true).blocked);
    // Cosmetic CSS
    let css = svc.cosmetic_css_for_page("https://news.example.com/article", &paused, true).unwrap();
    assert!(css.contains(".ad-banner-slot"));
    // YouTube mitigation script active on youtube.com, disabled when paused
    assert!(svc.youtube_mitigation_script("https://www.youtube.com/watch?v=123", &paused, true).is_some());
    let mut paused_yt = BTreeSet::new();
    paused_yt.insert("www.youtube.com".to_string());
    assert!(svc.youtube_mitigation_script("https://www.youtube.com/watch?v=123", &paused_yt, true).is_none());
    assert!(!svc.check_request("https://doubleclick.net/ad.js", "https://www.youtube.com/watch?v=123", "script", &paused_yt, true).blocked);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --lib adblock_engine`
Expected: FAIL.

- [ ] **Step 3: Create `assets/filters/default_rules.txt` and implement `src/adblock_engine.rs`**

- Bundle a curated offline baseline ruleset (major ad networks, trackers, common Turkish & global news ad containers, YouTube ad endpoints) embedded via `include_str!("../assets/filters/default_rules.txt")`.
- Use `adblock::lists::FilterSet` + `adblock::engine::Engine::from_filter_set`, serialize engine snapshot (`engine.serialize()`) to `filters/engine.dat` for instant <50 ms subsequent loads.
- Enforce hardcoded compatibility safe-list for `accounts.google.com`, `labs.google`, `aisandbox-pa.googleapis.com`, `googleusercontent.com`, `gstatic.com` auth/app endpoints.
- Implement `cosmetic_css_for_page` via `engine.url_cosmetic_resources(page_url)` generating `{selectors} { display: none !important; }` CSS.
- Implement `youtube_mitigation_script` returning a lightweight MutationObserver + ad-skip/mute/hide JS scriptlet scoped strictly to `youtube.com` hosts, completely suppressed when `youtube.com` is paused or adblock disabled.
- Implement `refresh_online_lists` fetching EasyList + EasyPrivacy via `ureq`, rebuilding the `Engine`, and updating `filters/engine.dat`.

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test --lib adblock_engine`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add assets/filters/default_rules.txt src/lib.rs src/adblock_engine.rs
git commit -m "feat: add adblock-rust engine with cosmetic hiding, YouTube mitigation, and Google safe-list"
```

---

### Task 6: N1 Zen Precision Layout Engine & Hit-Testing

**Files:**
- Create: `AnvilBrowser/src/ui/mod.rs`
- Create: `AnvilBrowser/src/ui/layout.rs`
- Modify: `AnvilBrowser/src/lib.rs`

**Interfaces:**
- Consumes: `crate::session::{SplitPane, TabId, WorkspaceId}`
- Produces:
  - `pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }` (`contains(px, py) -> bool`, `right()`, `bottom()`)
  - `pub struct ChromeLayout { pub top_bar: Rect, pub left_rail: Rect, pub url_box: Rect, pub back_btn: Rect, pub forward_btn: Rect, pub reload_btn: Rect, pub sidebar_toggle_btn: Rect, pub shield_btn: Rect, pub split_btn: Rect, pub ram_btn: Rect, pub menu_btn: Rect, pub win_min_btn: Rect, pub win_max_btn: Rect, pub win_close_btn: Rect, pub tab_rects: Vec<(TabId, Rect, Rect /*close_btn*/)>, pub new_tab_btn: Rect, pub workspace_rects: Vec<(WorkspaceId, Rect)>, pub settings_btn: Rect, pub primary_webview: Rect, pub secondary_webview: Option<Rect>, pub split_divider: Option<Rect> }`
  - `pub enum HitTarget { None, DragArea, SidebarToggle, Back, Forward, Reload, UrlBox, Shield, SplitToggle, RamPill, Menu, WinMin, WinMax, WinClose, Tab(TabId), TabClose(TabId), NewTab, Workspace(WorkspaceId), Settings, SplitDivider }`
  - `pub fn compute_layout(win_w: i32, win_h: i32, dpi_scale: f32, sidebar_expanded: bool, fullscreen: bool, split_ratio: Option<f32>, tab_ids: &[TabId], tab_scroll_offset: i32, workspace_ids: &[WorkspaceId]) -> ChromeLayout`
  - `pub fn hit_test(layout: &ChromeLayout, x: i32, y: i32) -> HitTarget`

- [ ] **Step 1: Write failing tests in `src/ui/layout.rs`**

Include Review Focus #5 (zero overlap, fullscreen 0 px collapse, narrow window + 150% DPI clamping):
```rust
#[test]
fn normal_layout_never_occludes_webviews_and_fullscreen_collapses_chrome_to_zero() {
    let l = compute_layout(1280, 720, 1.0, false, false, None, &[1, 2], 0, &[10, 20]);
    assert_eq!(l.top_bar.h, 36);
    assert_eq!(l.left_rail.w, 48);
    assert!(l.primary_webview.x >= l.left_rail.right());
    assert!(l.primary_webview.y >= l.top_bar.bottom());

    let fs = compute_layout(1280, 720, 1.0, true, true, None, &[1], 0, &[10]);
    assert_eq!(fs.top_bar.h, 0);
    assert_eq!(fs.left_rail.w, 0);
    assert_eq!(fs.primary_webview, Rect { x: 0, y: 0, w: 1280, h: 720 });
}

#[test]
fn narrow_window_hidpi_split_view_never_produces_negative_or_overlapping_rects() {
    let l = compute_layout(500, 320, 1.5, true, false, Some(0.5), &[1, 2, 3], 0, &[10, 20, 30]);
    assert!(l.primary_webview.w >= 0 && l.primary_webview.h >= 0);
    let right = l.secondary_webview.unwrap();
    assert!(right.w >= 0 && right.h >= 0);
    assert!(right.x >= l.primary_webview.right());
    assert!(l.primary_webview.x >= l.left_rail.right());
    assert!(l.primary_webview.y >= l.top_bar.bottom());
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --lib ui::layout`
Expected: FAIL.

- [ ] **Step 3: Implement `src/ui/layout.rs` and `src/ui/mod.rs`**

Scale base constants (`TOP_BAR = 36`, `RAIL_COLLAPSED = 48`, `RAIL_EXPANDED = 190`, `INSET_PAD = 6`, `SPLIT_GAP = 6`) by `dpi_scale.max(1.0)`. Clamp all computed widths/heights with `.max(0)`. When `fullscreen == true`, return zero-sized chrome rects and full `(0, 0, win_w, win_h)` viewport (splitting cleanly if Split View is active).

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test --lib ui::layout`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/lib.rs src/ui/mod.rs src/ui/layout.rs
git commit -m "feat: add N1 Zen Precision DPI-aware layout engine and hit-testing"
```

---

### Task 7: Vector SVG Icon Catalog & Native Rust Chrome Renderer

**Files:**
- Create: `AnvilBrowser/assets/icons/*.svg` (18 minimal 1.8 px-stroke vector SVGs: `sidebar.svg`, `back.svg`, `forward.svg`, `reload.svg`, `lock.svg`, `shield.svg`, `split.svg`, `plus.svg`, `close.svg`, `settings.svg`, `menu.svg`, `globe.svg`, `audio.svg`, `pin.svg`, `sleep.svg`, `win_min.svg`, `win_max.svg`, `win_close.svg`)
- Create: `AnvilBrowser/src/ui/icons.rs`
- Create: `AnvilBrowser/src/ui/renderer.rs`
- Modify: `AnvilBrowser/src/ui/mod.rs`

**Interfaces:**
- Consumes: `crate::theme::{Color, ThemeTokens}`, `crate::ui::layout::{ChromeLayout, HitTarget, Rect}`, `crate::session::{SplitPane, TabId, TabState, Workspace}`
- Produces:
  - `icons::IconId` (enum for all 18 SVG icons)
  - `icons::IconCache` (`new()`, `get_pixmap(&mut self, id: IconId, size_px: u32, tint: Color) -> &tiny_skia::Pixmap`)
  - `renderer::ChromeRenderState<'a>` (theme, layout, tabs, workspaces, active_workspace_id, active_tab_id, split_focused_pane, url_display, shield_count, adblock_paused_on_site, ram_mb, hovered_target, sidebar_expanded)
  - `renderer::ChromeRenderer` (`new()`, `render_to_bgra(&mut self, width: u32, height: u32, state: &ChromeRenderState) -> &[u8]`)

- [ ] **Step 1: Create crisp 1.8 px-stroke SVG files in `assets/icons/`**

Create all 18 clean `24x24` `stroke="currentColor" stroke-width="1.8"` SVG files (zero emojis).

- [ ] **Step 2: Write failing tests in `src/ui/icons.rs` and `src/ui/renderer.rs`**

```rust
#[test]
fn every_svg_icon_rasterizes_with_nonzero_pixels() {
    let mut cache = IconCache::new();
    for icon in IconId::ALL {
        let pm = cache.get_pixmap(icon, 18, Color::hex(0xF8FAFC));
        assert_eq!((pm.width(), pm.height()), (18, 18));
        assert!(pm.data().iter().any(|&b| b != 0), "icon {:?} rendered empty", icon);
    }
}

#[test]
fn chrome_renderer_produces_bgra_frame_for_all_eight_themes() {
    let mut renderer = ChromeRenderer::new();
    let layout = compute_layout(800, 500, 1.0, false, false, None, &[1], 0, &[10]);
    for theme in all_themes() {
        let buf = renderer.render_to_bgra(800, 500, &ChromeRenderState::sample(theme, &layout));
        assert_eq!(buf.len(), 800 * 500 * 4);
    }
}
```

- [ ] **Step 3: Run tests to verify they fail**

Run: `cargo test --lib ui::icons ui::renderer`
Expected: FAIL.

- [ ] **Step 4: Implement `src/ui/icons.rs` and `src/ui/renderer.rs`**

- `icons.rs`: Embed SVGs via `include_str!`, replace `currentColor` with `#RRGGBB`, parse with `resvg::usvg::Tree::from_str`, rasterize into `tiny_skia::Pixmap`, and cache by `(IconId, size_px, tint)`.
- `renderer.rs`: Paint Top Bar, Left Rail (tabs with active accent bar, dimmed sleeping opacity, audio/pin SVG badges, `+` button, workspace pills, settings icon), 6 px themed inset canvas frame with subtle rounded corner borders, Split View active pane accent line + divider handle, and hovered button states into a persistent `tiny_skia::Pixmap`, converting RGBA -> BGRA for zero-allocation Win32 `StretchDIBits` blitting. Use `cosmic-text` (`FontSystem` loading Windows system `Segoe UI`/`Inter` + `Consolas`/`JetBrains Mono`).

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test --lib ui::icons ui::renderer`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add assets/icons/ src/ui/mod.rs src/ui/icons.rs src/ui/renderer.rs
git commit -m "feat: add SVG icon cache and native tiny-skia/cosmic-text chrome renderer"
```

---

### Task 8: Windows Process-Tree RAM Monitor & WebView2 Tab Host

**Files:**
- Create: `AnvilBrowser/src/memory.rs`
- Create: `AnvilBrowser/src/platform/mod.rs`
- Create: `AnvilBrowser/src/platform/webview.rs`
- Modify: `AnvilBrowser/src/lib.rs`

**Interfaces:**
- Consumes: `crate::adblock_engine::AdblockService`, `crate::config::AppPaths`, `crate::session::TabId`, `crate::ui::layout::Rect`
- Produces:
  - `memory::measure_browser_tree_ram_mb(root_pids: &[u32]) -> u64`
  - `webview::WebViewEvent` (`TitleChanged(TabId, String)`, `UrlChanged(TabId, String)`, `NavigationCompleted(TabId)`, `AudioStateChanged(TabId, bool)`, `FullscreenChanged(TabId, bool)`, `AdBlocked(TabId)`, `OpenNewTab(String)`, `DownloadProgress { tab_id: TabId, url: String, filename: String, state: String }`, `PreviewCaptured(TabId, PathBuf)`, `ScrollCaptured(TabId, f64)`)
  - `webview::WebViewManager` (`new_normal(paths: &AppPaths, adblock: Arc<RwLock<AdblockService>>, paused: Arc<RwLock<BTreeSet<String>>>, enabled: Arc<AtomicBool>, event_tx: Sender<WebViewEvent>)`, `new_private(...)`, `create_or_wake_tab(parent_hwnd, tab_id, url, bounds, scroll_y, zoom)`, `set_tab_bounds(tab_id, bounds)`, `set_tab_visible(tab_id, visible, low_memory: bool)`, `prepare_and_sleep_tab(tab_id, preview_out_path)` [captures preview + scroll_y then closes WebView2], `close_tab(tab_id)`, `navigate(tab_id, url)`, `go_back(tab_id) -> bool`, `go_forward(tab_id) -> bool`, `reload(tab_id)`, `set_zoom(tab_id, factor)`, `open_devtools(tab_id)`, `find_in_page(tab_id, query)`, `browser_process_id() -> Option<u32>`)

- [ ] **Step 1: Write failing tests in `src/memory.rs` and `src/platform/webview.rs`**

In `src/memory.rs`, test `measure_browser_tree_ram_mb(&[std::process::id()]) > 0` (verifies Win32 `CreateToolhelp32Snapshot` + `K32GetProcessMemoryInfo` works on the real Windows host).
In `src/platform/webview.rs`, write unit tests for resource-type mapping (`COREWEBVIEW2_WEB_RESOURCE_CONTEXT` -> `"script"` / `"image"` / `"xhr"` / `"subdocument"` / etc.) and thumbnail downscaling helper (`resize_preview_jpeg(png_bytes) -> Result<Vec<u8>>` producing <= 240×140 JPEG under 40 KB).

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test --lib memory platform::webview`
Expected: FAIL.

- [ ] **Step 3: Implement `src/memory.rs` and `src/platform/webview.rs`**

- `memory.rs`: Walk `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)` to collect descendants of `root_pids` (current Rust PID + `CoreWebView2::BrowserProcessId`), open each PID with `PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ`, sum `WorkingSetSize` (or `PrivateUsage`), and return MB.
- `platform/webview.rs`:
  - Initialize one shared `ICoreWebView2Environment` via `CreateCoreWebView2EnvironmentWithOptions` (leaving User-Agent & Client Hints completely untouched; `IsInPrivateModeEnabled` set via `ICoreWebView2ControllerOptions` for Private windows).
  - On each tab creation: register `add_WebResourceRequested` (`"*"` filter) calling `AdblockService::check_request` and returning an empty `204` response on block + emitting `WebViewEvent::AdBlocked`; register `add_NavigationCompleted` injecting cosmetic CSS + YouTube mitigation script (when not paused) and restoring saved `scroll_y` + `zoom_factor`; register `add_ContainsFullScreenElementChanged`, `add_IsDocumentPlayingAudioChanged`, `add_DocumentTitleChanged`, `add_SourceChanged`, `add_DownloadStarting`; handle `add_NewWindowRequested` by checking if OAuth popup (e.g., `accounts.google.com` or `HasPosition`/`IsUserInitiated` popup features) -> create an owned popup HWND with `SetNewWindow` deferral preserving `window.opener`, otherwise cancel default popup and emit `WebViewEvent::OpenNewTab(uri)`.
  - On `set_tab_visible(id, false, true)`: call `SetIsVisible(false)` and `ICoreWebView2_19::SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW)`.
  - On `prepare_and_sleep_tab`: run `ExecuteScript("window.scrollY")` + `CapturePreview(PNG)` -> downscale to `240x140` JPEG in `cache/previews/{tab_id}.jpg` -> call `controller.Close()` and drop the tab's COM controller.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --lib memory platform::webview`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add src/lib.rs src/memory.rs src/platform/mod.rs src/platform/webview.rs
git commit -m "feat: add Win32 process-tree RAM monitor and WebView2 tab host"
```

---

### Task 9: Frameless Win32 Main Window, Native URL Input & Keyboard Shortcuts

**Files:**
- Create: `AnvilBrowser/src/platform/window.rs`
- Create: `AnvilBrowser/src/main.rs`
- Modify: `AnvilBrowser/src/platform/mod.rs`

**Interfaces:**
- Consumes: `crate::config::{AppPaths, Settings}`, `crate::storage::BrowserDb`, `crate::session::BrowserSession`, `crate::lifecycle::SleepCoordinator`, `crate::adblock_engine::AdblockService`, `crate::memory::measure_browser_tree_ram_mb`, `crate::ui::{layout, renderer}`, `crate::platform::webview::WebViewManager`
- Produces:
  - `window::run_browser_window(is_private: bool) -> Result<(), String>`
  - `main.rs` binary (`AnvilBrowser.exe`, supports `--private` flag spawned by `Ctrl+Shift+N` so Private windows run in complete isolation cleanly).

- [ ] **Step 1: Write unit tests for keyboard shortcut dispatch and URL-bar state transitions in `src/platform/window.rs`**

Test pure command mapping (`shortcut_to_action(vk, ctrl, shift) -> Option<BrowserAction>`) covering all 15 shortcuts from Spec §4.4 (`Ctrl+T`, `Ctrl+W`, `Ctrl+Shift+T`, `Ctrl+Tab`, `Ctrl+Shift+Tab`, `Ctrl+1..9`, `Ctrl+L`, `Ctrl+B`, `Ctrl+Shift+S`, `Ctrl+F`, `Ctrl+R`/`F5`, `Ctrl+Plus/Minus/0`, `Ctrl+Shift+N`, `F11`, `F12`).

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --lib platform::window`
Expected: FAIL.

- [ ] **Step 3: Implement `src/platform/window.rs` and `src/main.rs`**

- Register frameless Win32 window class (`WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU`) with `SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)` and `CoInitializeEx(COINIT_APARTMENTTHREADED)`.
- Handle `WM_NCCALCSIZE` (remove default titlebar while preserving native Aero Snap & resize borders), `WM_NCHITTEST` (resize borders + `HTCAPTION` on Top Bar drag area), `WM_SIZE` / `WM_DPICHANGED` (recompute `ChromeLayout`, reposition active WebView2 bounds + native URL `EDIT` HWND), `WM_PAINT` (blit `ChromeRenderer::render_to_bgra` via `StretchDIBits`).
- Create a native child Win32 `EDIT` control positioned inside `layout.url_box` (styled via `WM_CTLCOLOREDIT` with active theme `input_bg` and `fg`, `Inter`/`Segoe UI` font) so Turkish IME, clipboard, selection, and Enter-to-navigate (`resolve_omnibox`) work seamlessly.
- Wire mouse clicks (`WM_LBUTTONDOWN`, `WM_MBUTTONDOWN`, `WM_RBUTTONUP`, `WM_MOUSEMOVE` + `TrackMouseEvent`) to `hit_test`: sidebar toggle, back/forward (falling back to Rust `NavHistory` after sleep!), reload, tab switch/close/drag-to-reorder (`session.reorder_tab`), new tab, workspace switch (scheduling 45 s grace period via `SleepCoordinator`), Split View toggle & divider drag, bookmark toggle (`Ctrl+D` / menu -> `BrowserDb::add_bookmark` / `remove_bookmark`), window min/max/close.
- Run a 2-second Win32 timer (`SetTimer`) to refresh live RAM via `measure_browser_tree_ram_mb` and execute `SleepCoordinator::evaluate_due_sleeps` -> `WebViewManager::prepare_and_sleep_tab`.
- Support `F11` & `WebViewEvent::FullscreenChanged` borderless fullscreen toggle (hiding chrome + URL `EDIT` control to 0 px).
- Save `session.json` and `settings.json` cleanly on `WM_CLOSE`.

- [ ] **Step 4: Run tests and verify full binary builds on `x86_64-pc-windows-gnu`**

Run: `cargo test && cargo build`
Expected: PASS (all unit tests pass, `target/debug/anvil-browser.exe` compiles cleanly and `WebView2Loader.dll` is copied next to it).

- [ ] **Step 5: Commit**

```bash
git add src/platform/mod.rs src/platform/window.rs src/main.rs
git commit -m "feat: add frameless Win32 main window, native URL bar, and keyboard shortcuts"
```

---

### Task 10: Transient Owned Popup Overlays (`ui/popups.rs`) & End-to-End Verification

**Files:**
- Create: `AnvilBrowser/src/ui/popups.rs`
- Modify: `AnvilBrowser/src/ui/mod.rs`
- Modify: `AnvilBrowser/src/platform/window.rs`

**Interfaces:**
- Consumes: `crate::theme::{all_themes, ThemeId, ThemeTokens}`, `crate::session::{TabId, TabState, WorkspaceId}`, `crate::storage::{AutocompleteItem, Bookmark, DownloadEntry, HistoryEntry}`, `crate::ui::icons::IconCache`
- Produces:
  - `popups::PopupKind` (`HoverPreview(TabId)`, `ShieldMenu`, `RamMenu`, `MainMenu`, `SettingsDrawer`, `LibraryDrawer(LibraryTab)`, `Autocomplete`, `TabContextMenu(TabId)`, `FindBar`)
  - `popups::PopupAction` (events emitted back to main window: `SelectTheme(ThemeId)`, `ToggleAdblockSite(String)`, `RefreshAdblockLists`, `SleepAllInactive`, `TogglePinTab(TabId)`, `SleepTabNow(TabId)`, `OpenTabInSplit(TabId)`, `MoveTabWorkspace(TabId, WorkspaceId)`, `CloseTab(TabId)`, `Navigate(String)`, `OpenLibrary(LibraryTab)`, `OpenSettings`, `OpenPrivateWindow`, `OpenDevTools`, `FindQuery(String)`, `SetAutoSleepMinutes(u32)`, `SetSearchEngine(SearchEngine)`, `AddNeverSleepDomain(String)`, `RemoveNeverSleepDomain(String)`)
  - `popups::PopupHost` (`new(owner_hwnd)`, `show_hover_preview(screen_x, screen_y, tab, theme)`, `hide_hover_preview()`, `show_popover(kind, screen_rect, data, theme)`, `hide_popover()`, `reposition_on_owner_move(dx, dy)`)

- [ ] **Step 1: Write failing unit tests for popup positioning & hover-preview card rendering in `src/ui/popups.rs`**

Test that `compute_hover_preview_rect(tab_screen_rect, monitor_bounds)` places the `240x165` preview card right of the rail without overflowing the monitor bottom/right edges, and that `render_hover_preview_card` renders a non-empty BGRA surface for both an Active tab (with JPEG thumbnail) and a Sleeping tab (`"Uykuda · 0 MB"` badge, without needing live WebView2).

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test --lib ui::popups`
Expected: FAIL.

- [ ] **Step 3: Implement `src/ui/popups.rs` and wire into `src/platform/window.rs`**

- Create lightweight owned borderless Win32 popup HWNDs (`WS_POPUP | WS_EX_TOOLWINDOW`, owned by main HWND, Windows 11 `DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND`, optional `DWMWA_SYSTEMBACKDROP_TYPE` Acrylic when Theme 3 `Buzlu Cam` is active) that float cleanly **above WebView2** with zero airspace clipping and stay hidden (`SW_HIDE`, 0% CPU) when not open.
- **Tab Hover Preview Popover:** Triggered on `WM_MOUSEMOVE` over any tab in Left Rail (short 80 ms show / instant move between tabs / instant hide on leave). Loads cached `~20 KB` JPEG from `tab.preview_path` (or crisp themed placeholder if never captured yet), displays full title, domain, and status pill (`Aktif` / `Ses Açık` / `Korumalı` / `Uykuda · 0 MB`).
- **Shield Popover:** Shows tab blocked count, total session count, and one-click "Bu sitede duraklat / etkinleştir" toggle (updates `settings.json` and reloads active tab).
- **RAM Popover:** Shows active vs. sleeping tab counts, total process-tree RAM, and one-click "Tüm Pasif Sekmeleri Uyut" button.
- **Settings & Library Drawer:**
  - Live **8-Theme Picker** (clicking any of the 8 themes updates the entire browser chrome, URL `EDIT`, and popovers instantaneously and persists to `settings.json`).
  - Search engine selector, Auto-sleep timeout selector, Never-sleep domain manager (`labs.google` shown by default), Filter list online update button.
  - Bookmarks, History, and Downloads tabs.
- **Autocomplete Dropdown & Find Bar (`Ctrl+F`):** Owned popups positioned under URL bar / top-right of viewport.
- **Tab Right-Click Context Menu:** Sabitle / Koru, Şimdi Uyut, Yan Yana Aç (Split View), Çalışma Alanına Taşı, Çoğalt, Kapat.

- [ ] **Step 4: Run full automated test suite and release build**

Run: `cargo test && cargo build --release`
Expected: All unit tests PASS, `target/release/anvil-browser.exe` + `WebView2Loader.dll` built cleanly.

- [ ] **Step 5: Execute Spec §6 Verification Checklist**

Verify:
1. Cold start & idle chrome RAM (< 25 MB, 0% idle CPU) with restored session tabs sleeping.
2. Opening multiple tabs + "Tüm Pasif Sekmeleri Uyut" visibly drops RAM; hovering sleeping tabs shows cached previews without waking them; waking restores scroll & Back/Forward.
3. Adblock blocks network ads, hides cosmetic boxes, mitigates YouTube ads, and per-site Shield toggle works.
4. `accounts.google.com` OAuth login & Google Flow (`labs.google/fx/tools/flow`) load cleanly and never auto-sleep.
5. Unity WebGL browser game plays smoothly with HTML5 Fullscreen hiding all chrome + Pointer Lock working; YouTube & Spotify Web play audio/DRM cleanly and audio tabs survive workspace switches.
6. All 8 themes switch live; N1 chrome never occludes YouTube/Spotify/Flow controls; Left Rail toggles only on user action; Split View resizes and focuses both panes; hover previews & popovers float cleanly above WebView2.

- [ ] **Step 6: Commit**

```bash
git add src/ui/mod.rs src/ui/popups.rs src/platform/window.rs
git commit -m "feat: add transient owned popups, hover page previews, and settings/theme drawer"
```

---

### Task 11: Windows Setup Installer (`AnvilBrowser-Setup-v0.1.0.exe` via Inno Setup 6)

**Files:**
- Create: `AnvilBrowser/installer/anvilbrowser.ico` (crisp multi-resolution `.ico` generated from AnvilBrowser SVG emblem)
- Create: `AnvilBrowser/installer/AnvilBrowser.iss`
- Create: `AnvilBrowser/dist/AnvilBrowser-Setup-v0.1.0.exe` (built by `ISCC.exe`, ignored or tracked per `.gitignore` — add `/dist` check cleanly)

**Interfaces:**
- Consumes: `target/release/anvil-browser.exe` (installed as `AnvilBrowser.exe`) and `target/release/WebView2Loader.dll`
- Produces: `AnvilBrowser/installer/AnvilBrowser.iss`, `AnvilBrowser/installer/anvilbrowser.ico`, and compiled `AnvilBrowser/dist/AnvilBrowser-Setup-v0.1.0.exe`

**Requirements:**
- Turkish + English Inno Setup 6 wizard (`Turkish.isl`, `Default.isl`, `WizardStyle=modern`, `ArchitecturesAllowed=x64compatible`, `ArchitecturesInstallIn64BitMode=x64compatible`, `PrivilegesRequired=admin`).
- Default install directory: `{autopf}\AnvilBrowser` (`C:\Program Files\AnvilBrowser`, `DisableDirPage=no` so user can change it).
- Interactive checkboxes asking the user:
  - `desktopicon`: `"Masaüstünde kısayol oluştur"` (Desktop shortcut)
  - `startmenuicon`: `"Başlat Menüsünde kısayol oluştur"` (Start Menu shortcut + uninstaller shortcut under `{group}`, `AllowNoIcons=yes`, `DisableProgramGroupPage=yes` so it asks via the clean checkbox without duplicate confusing prompts).
- Packages `AnvilBrowser.exe`, `WebView2Loader.dll`, and `anvilbrowser.ico`.
- Launches `AnvilBrowser.exe` via `explorer.exe` (Medium IL) on optional post-install checkbox, refreshes icon cache (`ie4uinit.exe`), and includes clean Windows uninstaller.

- [ ] **Step 1:** Generate crisp multi-size `installer/anvilbrowser.ico` (`16x16`, `32x32`, `48x48`, `256x256`) and create `installer/AnvilBrowser.iss`.
- [ ] **Step 2:** Build `cargo build --release --offline`, verify both `target/release/anvil-browser.exe` and `target/release/WebView2Loader.dll` exist.
- [ ] **Step 3:** Compile `installer/AnvilBrowser.iss` with `%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe` and verify `dist/AnvilBrowser-Setup-v0.1.0.exe` is produced cleanly with exit code 0.
- [ ] **Step 4:** Commit `installer/AnvilBrowser.iss` and `installer/anvilbrowser.ico`.
