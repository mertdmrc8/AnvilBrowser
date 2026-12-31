use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config::{atomic_write_bytes, canonical_internal_url, HOME_PAGE_URL};

pub type TabId = u64;
pub type WorkspaceId = u64;

pub const DEFAULT_NEW_TAB_URL: &str = HOME_PAGE_URL;
pub const DEFAULT_NEW_TAB_TITLE: &str = "Yeni Sekme";

const MAX_NAV_HISTORY: usize = 100;
const MAX_CLOSED_TABS: usize = 25;
const MIN_SPLIT_RATIO: f32 = 0.30;
const MAX_SPLIT_RATIO: f32 = 0.70;
const DEFAULT_SPLIT_RATIO: f32 = 0.50;
const MIN_ZOOM_FACTOR: f64 = 0.25;
const MAX_ZOOM_FACTOR: f64 = 5.0;
const DEFAULT_ZOOM_FACTOR: f64 = 1.0;
const DEFAULT_WORKSPACE_FALLBACK_NAME: &str = "Yeni Alan";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabLifecycleState {
    Active,
    BackgroundLive,
    Sleeping,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SplitPane {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabGroupColor {
    Blue,
    Emerald,
    Amber,
    Rose,
    Violet,
    Cyan,
}

impl TabGroupColor {
    pub fn all() -> &'static [TabGroupColor] {
        &[
            Self::Blue,
            Self::Emerald,
            Self::Amber,
            Self::Rose,
            Self::Violet,
            Self::Cyan,
        ]
    }

    pub fn label_tr(self) -> &'static str {
        match self {
            Self::Blue => "Mavi",
            Self::Emerald => "Zümrüt",
            Self::Amber => "Kehribar",
            Self::Rose => "Gül",
            Self::Violet => "Mor",
            Self::Cyan => "Camgöbeği",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Blue => Self::Emerald,
            Self::Emerald => Self::Amber,
            Self::Amber => Self::Rose,
            Self::Rose => Self::Violet,
            Self::Violet => Self::Cyan,
            Self::Cyan => Self::Blue,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabGroup {
    pub id: u64,
    pub name: String,
    pub color: TabGroupColor,
    #[serde(default)]
    pub collapsed: bool,
}

fn default_true() -> bool {
    true
}

/// Bounded per-tab navigation stack for seamless Back/Forward across tab sleep and cold start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NavHistory {
    pub entries: Vec<String>,
    pub index: usize,
}

impl Default for NavHistory {
    fn default() -> Self {
        Self::new(DEFAULT_NEW_TAB_URL)
    }
}

impl NavHistory {
    pub fn new(initial_url: impl Into<String>) -> Self {
        let entry = sanitize_browser_url(&initial_url.into());
        Self {
            entries: vec![entry],
            index: 0,
        }
    }

    pub fn push_url(&mut self, url: impl Into<String>) {
        let raw = url.into();
        if raw.trim().is_empty() {
            return;
        }
        let url = sanitize_browser_url(&raw);
        if self.entries.is_empty() {
            self.entries.push(url);
            self.index = 0;
            return;
        }
        self.index = self.index.min(self.entries.len() - 1);
        if self.entries[self.index] == url {
            return;
        }
        self.entries.truncate(self.index + 1);
        self.entries.push(url);
        if self.entries.len() > MAX_NAV_HISTORY {
            let excess = self.entries.len() - MAX_NAV_HISTORY;
            self.entries.drain(0..excess);
        }
        self.index = self.entries.len() - 1;
    }

    pub fn can_go_back(&self) -> bool {
        !self.entries.is_empty() && self.index.min(self.entries.len() - 1) > 0
    }

    pub fn can_go_forward(&self) -> bool {
        !self.entries.is_empty() && self.index.saturating_add(1) < self.entries.len()
    }

    pub fn go_back(&mut self) -> Option<&str> {
        if self.entries.is_empty() {
            return None;
        }
        self.index = self.index.min(self.entries.len() - 1);
        if self.index == 0 {
            return None;
        }
        self.index -= 1;
        self.entries.get(self.index).map(String::as_str)
    }

    pub fn go_forward(&mut self) -> Option<&str> {
        if !self.can_go_forward() {
            return None;
        }
        self.index += 1;
        self.entries.get(self.index).map(String::as_str)
    }

    pub fn jump_to(&mut self, index: usize) -> Option<&str> {
        if index >= self.entries.len() {
            return None;
        }
        self.index = index;
        self.entries.get(self.index).map(String::as_str)
    }

    pub fn current(&self) -> &str {
        self.entries
            .get(self.index)
            .or_else(|| self.entries.last())
            .map(String::as_str)
            .unwrap_or(DEFAULT_NEW_TAB_URL)
    }

    fn sanitize(&mut self, fallback_url: &str) {
        if self.entries.is_empty() {
            self.entries.push(sanitize_browser_url(fallback_url));
            self.index = 0;
            return;
        }
        for entry in &mut self.entries {
            *entry = sanitize_browser_url(entry);
        }
        if self.entries.len() > MAX_NAV_HISTORY {
            let excess = self.entries.len() - MAX_NAV_HISTORY;
            self.entries.drain(0..excess);
            self.index = self.index.saturating_sub(excess);
        }
        self.index = self.index.min(self.entries.len() - 1);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabState {
    pub id: TabId,
    pub url: String,
    pub title: String,
    pub history: NavHistory,
    pub pinned: bool,
    pub playing_audio: bool,
    pub active_download: bool,
    pub blocked_count: u32,
    pub scroll_y: f64,
    pub zoom_factor: f64,
    pub preview_path: Option<String>,
    #[serde(default)]
    pub favicon_path: Option<String>,
    #[serde(default)]
    pub muted: bool,
    #[serde(skip)]
    pub is_loading: bool,
    #[serde(skip)]
    pub tls_valid: Option<bool>,
    #[serde(skip)]
    pub crashed: bool,
    #[serde(skip)]
    pub form_dirty: bool,
    #[serde(default)]
    pub group_id: Option<u64>,
    pub lifecycle: TabLifecycleState,
    pub last_active_epoch_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SplitState {
    pub left: TabId,
    pub right: TabId,
    pub ratio: f32,
    pub focused: SplitPane,
}

impl SplitState {
    fn tab_for_pane(self, pane: SplitPane) -> TabId {
        match pane {
            SplitPane::Left => self.left,
            SplitPane::Right => self.right,
        }
    }

    fn contains(self, tab_id: TabId) -> bool {
        self.left == tab_id || self.right == tab_id
    }

    fn other(self, tab_id: TabId) -> TabId {
        if self.left == tab_id {
            self.right
        } else {
            self.left
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub id: WorkspaceId,
    pub name: String,
    pub badge: String,
    pub tabs: Vec<TabState>,
    pub active_tab: TabId,
    pub split: Option<SplitState>,
    #[serde(default)]
    pub groups: Vec<TabGroup>,
}

fn default_zoom_one() -> f64 {
    DEFAULT_ZOOM_FACTOR
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClosedTabRecord {
    pub workspace_id: WorkspaceId,
    pub url: String,
    pub title: String,
    pub pinned: bool,
    #[serde(default)]
    pub history: NavHistory,
    #[serde(default)]
    pub scroll_y: f64,
    #[serde(default = "default_zoom_one")]
    pub zoom_factor: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloseTabOutcome {
    pub closed_id: TabId,
    pub new_active_tab: TabId,
    pub preview_to_delete: Option<String>,
    pub spawned_replacement: Option<TabId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserSession {
    workspaces: Vec<Workspace>,
    active_workspace: WorkspaceId,
    next_tab_id: TabId,
    next_workspace_id: WorkspaceId,
    #[serde(default)]
    next_group_id: u64,
    #[serde(default)]
    closed_tabs: Vec<ClosedTabRecord>,
    #[serde(default = "default_true")]
    pub clean_shutdown: bool,
}

impl BrowserSession {
    /// Creates the default 3-workspace session (`Genel`, `Video / Flow`, `Oyun`)
    /// with only the active workspace's initial tab marked `Active`.
    pub fn new_default(now_ms: u64) -> Self {
        let mut session = Self {
            workspaces: Vec::new(),
            active_workspace: 0,
            next_tab_id: 1,
            next_workspace_id: 1,
            next_group_id: 1,
            closed_tabs: Vec::new(),
            clean_shutdown: true,
        };

        let genel_id = session.push_new_workspace("Genel", TabLifecycleState::Active, now_ms);
        let _ = session.push_new_workspace("Video / Flow", TabLifecycleState::Sleeping, now_ms);
        let _ = session.push_new_workspace("Oyun", TabLifecycleState::Sleeping, now_ms);
        session.active_workspace = genel_id;
        session
    }

    pub fn workspaces(&self) -> &[Workspace] {
        &self.workspaces
    }

    pub fn active_workspace_id(&self) -> WorkspaceId {
        self.active_workspace
    }

    pub fn active_workspace(&self) -> &Workspace {
        let idx = self.active_workspace_index();
        &self.workspaces[idx]
    }

    pub fn active_workspace_mut(&mut self) -> &mut Workspace {
        let idx = self.active_workspace_index();
        &mut self.workspaces[idx]
    }

    pub fn tab(&self, tab_id: TabId) -> Option<&TabState> {
        self.workspaces
            .iter()
            .flat_map(|ws| ws.tabs.iter())
            .find(|tab| tab.id == tab_id)
    }

    pub fn tab_mut(&mut self, tab_id: TabId) -> Option<&mut TabState> {
        self.workspaces
            .iter_mut()
            .flat_map(|ws| ws.tabs.iter_mut())
            .find(|tab| tab.id == tab_id)
    }

    pub fn focused_tab_id(&self) -> TabId {
        let ws = self.active_workspace();
        match ws.split {
            Some(split) => split.tab_for_pane(split.focused),
            None => ws.active_tab,
        }
    }

    pub fn visible_tab_ids(&self) -> Vec<TabId> {
        visible_tab_ids_for(self.active_workspace())
    }

    pub fn total_tab_count(&self) -> usize {
        self.workspaces.iter().map(|ws| ws.tabs.len()).sum()
    }

    /// Counts open tabs excluding untouched default placeholder tabs (`anvil://home`,
    /// `about:blank`, or empty) in inactive workspaces.
    pub fn meaningful_open_tab_count(&self) -> usize {
        let active_ws_id = self.active_workspace;
        let mut total = 0usize;
        for ws in &self.workspaces {
            if ws.id == active_ws_id || ws.tabs.len() > 1 {
                total += ws.tabs.len();
            } else if let Some(tab) = ws.tabs.first() {
                let trimmed = tab.url.trim();
                let is_placeholder = trimmed.is_empty()
                    || trimmed.eq_ignore_ascii_case("about:blank")
                    || trimmed.eq_ignore_ascii_case(DEFAULT_NEW_TAB_URL);
                if !is_placeholder {
                    total += 1;
                }
            }
        }
        total
    }

    /// Inserts and activates a cross-window transferred tab with its full state (`title`,
    /// `pinned`, `muted`, `zoom_factor`, `scroll_y`, and `NavHistory`) at an optional target
    /// index in the active workspace while respecting the pinned-tab boundary.
    pub fn insert_transferred_tab(
        &mut self,
        payload: &crate::single_instance::TransferredTabPayload,
        insert_index: Option<usize>,
        now_ms: u64,
    ) -> TabId {
        let tab_id = self.alloc_tab_id();
        let mut tab = build_tab(
            tab_id,
            payload.url.clone(),
            (!payload.title.trim().is_empty()).then(|| payload.title.clone()),
            payload.pinned,
            TabLifecycleState::Active,
            now_ms,
        );
        tab.muted = payload.muted;
        tab.zoom_factor = sanitize_zoom_factor(payload.zoom_factor);
        tab.scroll_y = if payload.scroll_y.is_finite() && payload.scroll_y >= 0.0 {
            payload.scroll_y.min(1_000_000.0)
        } else {
            0.0
        };
        let mut history = NavHistory {
            entries: payload.history_entries.clone(),
            index: payload.history_index,
        };
        history.sanitize(&tab.url);
        tab.history = history;

        let ws = self.active_workspace_mut();
        let pinned_count = ws.tabs.iter().filter(|t| t.pinned).count();
        let idx = if tab.pinned {
            insert_index.map_or(pinned_count, |i| i.min(pinned_count))
        } else {
            insert_index.map_or(ws.tabs.len(), |i| i.clamp(pinned_count, ws.tabs.len()))
        };
        ws.tabs.insert(idx, tab);

        if let Some(mut split) = ws.split {
            let replaced = match split.focused {
                SplitPane::Left => {
                    let prev = split.left;
                    split.left = tab_id;
                    prev
                }
                SplitPane::Right => {
                    let prev = split.right;
                    split.right = tab_id;
                    prev
                }
            };
            ws.split = Some(split);
            ws.active_tab = tab_id;
            demote_if_active(ws, replaced, now_ms);
        } else {
            let prev = ws.active_tab;
            ws.active_tab = tab_id;
            demote_if_active(ws, prev, now_ms);
        }
        promote_tab_active(ws, tab_id, now_ms);
        tab_id
    }

    /// Applies a [`crate::single_instance::TransferredTabPayload`] onto an existing tab (e.g.
    /// the initial startup tab of a freshly spawned detached window), preserving its full state
    /// and navigation history without leaving a phantom `anvil://home` Back entry.
    pub fn apply_transferred_tab_to(
        &mut self,
        tab_id: TabId,
        payload: &crate::single_instance::TransferredTabPayload,
    ) -> bool {
        let Some((ws_idx, tab_idx)) = self.find_tab_location(tab_id) else {
            return false;
        };
        let url = normalize_url(payload.url.clone());
        let title = resolve_title(&url, &payload.title);
        let mut history = NavHistory {
            entries: payload.history_entries.clone(),
            index: payload.history_index,
        };
        history.sanitize(&url);
        let scroll_y = if payload.scroll_y.is_finite() && payload.scroll_y >= 0.0 {
            payload.scroll_y.min(1_000_000.0)
        } else {
            0.0
        };
        let zoom_factor = sanitize_zoom_factor(payload.zoom_factor);

        let ws = &mut self.workspaces[ws_idx];
        let tab = &mut ws.tabs[tab_idx];
        tab.url = url;
        tab.title = title;
        tab.pinned = payload.pinned;
        tab.muted = payload.muted;
        tab.zoom_factor = zoom_factor;
        tab.scroll_y = scroll_y;
        tab.history = history;
        if tab.pinned {
            tab.group_id = None;
            prune_empty_groups(ws);
        }
        ws.tabs.sort_by_key(|t| !t.pinned);
        true
    }

    pub fn open_tab(&mut self, url: impl Into<String>, now_ms: u64) -> TabId {
        let tab_id = self.alloc_tab_id();
        let tab = build_tab(
            tab_id,
            url.into(),
            None,
            false,
            TabLifecycleState::Active,
            now_ms,
        );
        let ws = self.active_workspace_mut();
        place_opened_tab_in_workspace(ws, tab, true, now_ms);
        tab_id
    }

    /// Opens a new tab in the active workspace without changing focus or Split View panes.
    pub fn open_tab_background(&mut self, url: impl Into<String>, now_ms: u64) -> TabId {
        let tab_id = self.alloc_tab_id();
        let tab = build_tab(
            tab_id,
            url.into(),
            None,
            false,
            TabLifecycleState::Sleeping,
            now_ms,
        );
        let ws = self.active_workspace_mut();
        ws.tabs.push(tab);
        tab_id
    }

    pub fn record_navigation(
        &mut self,
        tab_id: TabId,
        url: impl Into<String>,
        title: impl Into<String>,
    ) {
        let Some(tab) = self.tab_mut(tab_id) else {
            return;
        };
        let url = normalize_url(url.into());
        let title = title.into();
        tab.url = url.clone();
        tab.title = resolve_title(&url, &title);
        tab.history.push_url(url);
    }

    pub fn jump_history(&mut self, tab_id: TabId, target_index: usize) -> Option<String> {
        let tab = self.tab_mut(tab_id)?;
        let url = tab.history.jump_to(target_index)?.to_string();
        if tab.url != url {
            tab.url = url.clone();
            tab.title = resolve_title(&url, "");
        }
        Some(url)
    }

    pub fn close_tab(&mut self, tab_id: TabId, now_ms: u64) -> Option<CloseTabOutcome> {
        self.close_tab_ex(tab_id, now_ms, true)
    }

    pub fn close_tab_ex(
        &mut self,
        tab_id: TabId,
        now_ms: u64,
        record_closed: bool,
    ) -> Option<CloseTabOutcome> {
        let (ws_idx, tab_idx) = self.find_tab_location(tab_id)?;
        let is_active_ws = self.workspaces[ws_idx].id == self.active_workspace;
        let ws_id = self.workspaces[ws_idx].id;

        let removed = self.workspaces[ws_idx].tabs.remove(tab_idx);
        let preview_to_delete = removed.preview_path.clone();

        if record_closed
            && !(removed.url == DEFAULT_NEW_TAB_URL && removed.history.entries.len() <= 1)
        {
            self.push_closed_tab(ClosedTabRecord {
                workspace_id: ws_id,
                url: removed.url,
                title: removed.title,
                pinned: removed.pinned,
                history: removed.history,
                scroll_y: removed.scroll_y,
                zoom_factor: removed.zoom_factor,
            });
        }

        if self.workspaces[ws_idx].tabs.is_empty() {
            let repl_id = self.spawn_replacement_tab(ws_idx, is_active_ws, now_ms);
            prune_empty_groups(&mut self.workspaces[ws_idx]);
            return Some(CloseTabOutcome {
                closed_id: tab_id,
                new_active_tab: repl_id,
                preview_to_delete,
                spawned_replacement: Some(repl_id),
            });
        }

        let ws = &mut self.workspaces[ws_idx];
        let new_active_tab = cleanup_after_tab_removal(ws, tab_id, tab_idx, is_active_ws, now_ms);
        prune_empty_groups(ws);

        Some(CloseTabOutcome {
            closed_id: tab_id,
            new_active_tab,
            preview_to_delete,
            spawned_replacement: None,
        })
    }

    pub fn can_reopen_closed_tab(&self) -> bool {
        !self.closed_tabs.is_empty()
    }

    pub fn closed_tabs(&self) -> &[ClosedTabRecord] {
        &self.closed_tabs
    }

    pub fn reopen_closed_tab(&mut self, now_ms: u64) -> Option<TabId> {
        self.reopen_closed_tab_with_candidates(now_ms)
            .map(|(id, _)| id)
    }

    pub fn reopen_closed_tab_with_candidates(
        &mut self,
        now_ms: u64,
    ) -> Option<(TabId, Vec<TabId>)> {
        if self.closed_tabs.is_empty() {
            return None;
        }
        let last_idx = self.closed_tabs.len() - 1;
        self.reopen_closed_tab_at_with_candidates(last_idx, now_ms)
    }

    pub fn reopen_closed_tab_at_with_candidates(
        &mut self,
        index: usize,
        now_ms: u64,
    ) -> Option<(TabId, Vec<TabId>)> {
        if index >= self.closed_tabs.len() {
            return None;
        }
        let record = self.closed_tabs.remove(index);
        let target_ws_idx = self
            .workspaces
            .iter()
            .position(|ws| ws.id == record.workspace_id)
            .unwrap_or_else(|| self.active_workspace_index());
        let target_ws_id = self.workspaces[target_ws_idx].id;

        let mut switched_candidates = Vec::new();
        if target_ws_id != self.active_workspace {
            let old_idx = self.active_workspace_index();
            switched_candidates =
                demote_workspace_tabs_on_switch(&mut self.workspaces[old_idx], now_ms);
            self.active_workspace = target_ws_id;
        }

        let tab_id = self.alloc_tab_id();
        let mut tab = build_tab(
            tab_id,
            record.url,
            Some(record.title),
            record.pinned,
            TabLifecycleState::Active,
            now_ms,
        );
        let mut history = record.history;
        history.sanitize(&tab.url);
        tab.history = history;
        tab.scroll_y = if record.scroll_y.is_finite() && record.scroll_y >= 0.0 {
            record.scroll_y
        } else {
            0.0
        };
        tab.zoom_factor = sanitize_zoom_factor(record.zoom_factor);

        let ws = &mut self.workspaces[target_ws_idx];
        place_opened_tab_in_workspace(ws, tab, true, now_ms);
        activate_visible_tabs(ws, now_ms);
        Some((tab_id, switched_candidates))
    }

    /// Deep-copies `tab_id` (`history`, `scroll_y`, `zoom_factor`) and inserts the clone
    /// immediately after the source tab.
    pub fn duplicate_tab(&mut self, tab_id: TabId, now_ms: u64) -> Option<TabId> {
        let (ws_idx, tab_idx) = self.find_tab_location(tab_id)?;
        let source = self.workspaces[ws_idx].tabs[tab_idx].clone();
        let is_active_ws = self.workspaces[ws_idx].id == self.active_workspace;
        let new_id = self.alloc_tab_id();
        let mut clone_tab = build_tab(
            new_id,
            source.url,
            Some(source.title),
            false,
            if is_active_ws {
                TabLifecycleState::Active
            } else {
                TabLifecycleState::Sleeping
            },
            now_ms,
        );
        clone_tab.history = source.history;
        clone_tab.scroll_y = source.scroll_y;
        clone_tab.zoom_factor = source.zoom_factor;

        let ws = &mut self.workspaces[ws_idx];
        let pinned_count = ws.tabs.iter().filter(|t| t.pinned).count();
        let insert_idx = (tab_idx + 1).max(pinned_count).min(ws.tabs.len());
        ws.tabs.insert(insert_idx, clone_tab);
        if is_active_ws {
            if let Some(mut split) = ws.split {
                let replaced = match split.focused {
                    SplitPane::Left => {
                        let prev = split.left;
                        split.left = new_id;
                        prev
                    }
                    SplitPane::Right => {
                        let prev = split.right;
                        split.right = new_id;
                        prev
                    }
                };
                ws.split = Some(split);
                ws.active_tab = new_id;
                demote_if_active(ws, replaced, now_ms);
            } else {
                let prev = ws.active_tab;
                ws.active_tab = new_id;
                demote_if_active(ws, prev, now_ms);
            }
            promote_tab_active(ws, new_id, now_ms);
        }
        Some(new_id)
    }

    pub fn activate_tab(&mut self, tab_id: TabId, now_ms: u64) -> bool {
        let ws = self.active_workspace_mut();
        if !ws.tabs.iter().any(|t| t.id == tab_id) {
            return false;
        }

        if let Some(gid) = ws.tabs.iter().find(|t| t.id == tab_id).and_then(|t| t.group_id) {
            if let Some(group) = ws.groups.iter_mut().find(|g| g.id == gid) {
                group.collapsed = false;
            }
        }

        if let Some(mut split) = ws.split {
            if split.left == tab_id {
                split.focused = SplitPane::Left;
                ws.split = Some(split);
                ws.active_tab = tab_id;
            } else if split.right == tab_id {
                split.focused = SplitPane::Right;
                ws.split = Some(split);
                ws.active_tab = tab_id;
            } else {
                let replaced = match split.focused {
                    SplitPane::Left => {
                        let prev = split.left;
                        split.left = tab_id;
                        prev
                    }
                    SplitPane::Right => {
                        let prev = split.right;
                        split.right = tab_id;
                        prev
                    }
                };
                ws.split = Some(split);
                ws.active_tab = tab_id;
                demote_if_active(ws, replaced, now_ms);
            }
        } else {
            let prev = ws.active_tab;
            ws.active_tab = tab_id;
            if prev != tab_id {
                demote_if_active(ws, prev, now_ms);
            }
        }

        promote_tab_active(ws, tab_id, now_ms);
        true
    }

    /// Toggles `pinned` on `tab_id` and stably groups pinned tabs at the front of the workspace.
    /// Pinning a grouped tab clears its `group_id` and prunes any empty group left behind.
    /// Returns `false` if `tab_id` does not exist.
    pub fn toggle_pin(&mut self, tab_id: TabId) -> bool {
        let Some((ws_idx, tab_idx)) = self.find_tab_location(tab_id) else {
            return false;
        };
        let ws = &mut self.workspaces[ws_idx];
        ws.tabs[tab_idx].pinned = !ws.tabs[tab_idx].pinned;
        if ws.tabs[tab_idx].pinned {
            ws.tabs[tab_idx].group_id = None;
            prune_empty_groups(ws);
        }
        ws.tabs.sort_by_key(|t| !t.pinned);
        true
    }

    pub fn reorder_tab(&mut self, from_idx: usize, to_idx: usize) -> bool {
        let ws = self.active_workspace_mut();
        let len = ws.tabs.len();
        if from_idx >= len || to_idx >= len {
            return false;
        }
        let pinned_count = ws.tabs.iter().filter(|t| t.pinned).count();
        let clamped_to = if ws.tabs[from_idx].pinned {
            to_idx.min(pinned_count.saturating_sub(1))
        } else {
            to_idx.max(pinned_count).min(len - 1)
        };
        if from_idx != clamped_to {
            let tab = ws.tabs.remove(from_idx);
            ws.tabs.insert(clamped_to, tab);
            true
        } else {
            false
        }
    }

    /// Toggles Split View on the active workspace. Returns `true` if Split View is now active.
    pub fn toggle_split_view(&mut self, now_ms: u64) -> bool {
        let ws_idx = self.active_workspace_index();
        if let Some(split) = self.workspaces[ws_idx].split {
            let focused_id = split.tab_for_pane(split.focused);
            let other_id = split.other(focused_id);
            let ws = &mut self.workspaces[ws_idx];
            ws.split = None;
            ws.active_tab = focused_id;
            promote_tab_active(ws, focused_id, now_ms);
            demote_if_active(ws, other_id, now_ms);
            return false;
        }

        let left_id = self.workspaces[ws_idx].active_tab;
        let right_id = if self.workspaces[ws_idx].tabs.len() >= 2 {
            let ws = &self.workspaces[ws_idx];
            let left_pos = ws.tabs.iter().position(|t| t.id == left_id).unwrap_or(0);
            let next_pos = (left_pos + 1) % ws.tabs.len();
            ws.tabs[next_pos].id
        } else {
            let new_id = self.alloc_tab_id();
            let second = build_tab(
                new_id,
                DEFAULT_NEW_TAB_URL.to_string(),
                Some(DEFAULT_NEW_TAB_TITLE.to_string()),
                false,
                TabLifecycleState::Active,
                now_ms,
            );
            self.workspaces[ws_idx].tabs.push(second);
            new_id
        };

        let ws = &mut self.workspaces[ws_idx];
        ws.split = Some(SplitState {
            left: left_id,
            right: right_id,
            ratio: DEFAULT_SPLIT_RATIO,
            focused: SplitPane::Left,
        });
        ws.active_tab = left_id;
        promote_tab_active(ws, left_id, now_ms);
        promote_tab_active(ws, right_id, now_ms);
        true
    }

    pub fn open_tab_in_split(&mut self, tab_id: TabId, now_ms: u64) -> bool {
        let ws = self.active_workspace_mut();
        if !ws.tabs.iter().any(|t| t.id == tab_id) {
            return false;
        }

        if let Some(gid) = ws.tabs.iter().find(|t| t.id == tab_id).and_then(|t| t.group_id) {
            if let Some(group) = ws.groups.iter_mut().find(|g| g.id == gid) {
                group.collapsed = false;
            }
        }

        if let Some(mut split) = ws.split {
            if split.left == tab_id {
                split.focused = SplitPane::Left;
                ws.split = Some(split);
                ws.active_tab = tab_id;
                promote_tab_active(ws, tab_id, now_ms);
                return true;
            }
            if split.right == tab_id {
                split.focused = SplitPane::Right;
                ws.split = Some(split);
                ws.active_tab = tab_id;
                promote_tab_active(ws, tab_id, now_ms);
                return true;
            }
            let replaced = split.right;
            split.right = tab_id;
            split.focused = SplitPane::Right;
            ws.split = Some(split);
            ws.active_tab = tab_id;
            demote_if_active(ws, replaced, now_ms);
            promote_tab_active(ws, tab_id, now_ms);
            return true;
        }

        if ws.active_tab == tab_id {
            return false;
        }

        let left_id = ws.active_tab;
        ws.split = Some(SplitState {
            left: left_id,
            right: tab_id,
            ratio: DEFAULT_SPLIT_RATIO,
            focused: SplitPane::Right,
        });
        ws.active_tab = tab_id;
        promote_tab_active(ws, left_id, now_ms);
        promote_tab_active(ws, tab_id, now_ms);
        true
    }

    /// Creates a new tab with `url` and places it directly into Split View without clobbering
    /// the previously active/focused pane.
    pub fn open_url_in_split(&mut self, url: String, now_ms: u64) -> TabId {
        let new_id = self.alloc_tab_id();
        let tab = build_tab(
            new_id,
            url,
            None,
            false,
            TabLifecycleState::Active,
            now_ms,
        );
        let ws = self.active_workspace_mut();
        ws.tabs.push(tab);

        if let Some(mut split) = ws.split {
            let replaced = match split.focused {
                SplitPane::Left => {
                    let prev = split.right;
                    split.right = new_id;
                    split.focused = SplitPane::Right;
                    prev
                }
                SplitPane::Right => {
                    let prev = split.left;
                    split.left = new_id;
                    split.focused = SplitPane::Left;
                    prev
                }
            };
            ws.split = Some(split);
            ws.active_tab = new_id;
            demote_if_active(ws, replaced, now_ms);
            promote_tab_active(ws, split.left, now_ms);
            promote_tab_active(ws, split.right, now_ms);
        } else {
            let prev_active = ws.active_tab;
            ws.split = Some(SplitState {
                left: prev_active,
                right: new_id,
                ratio: DEFAULT_SPLIT_RATIO,
                focused: SplitPane::Right,
            });
            ws.active_tab = new_id;
            promote_tab_active(ws, prev_active, now_ms);
            promote_tab_active(ws, new_id, now_ms);
        }

        new_id
    }

    /// Returns tab IDs ordered by most recently used (`last_active_epoch_ms` descending,
    /// deterministic `TabId` tie-breaker, focused tab always first).
    pub fn mru_tab_ids(&self, include_all_workspaces: bool) -> Vec<TabId> {
        let focused = self.focused_tab_id();
        let mut entries: Vec<(bool, u64, TabId)> = if include_all_workspaces {
            self.workspaces
                .iter()
                .flat_map(|ws| ws.tabs.iter())
                .map(|t| (t.id == focused, t.last_active_epoch_ms, t.id))
                .collect()
        } else {
            self.active_workspace()
                .tabs
                .iter()
                .map(|t| (t.id == focused, t.last_active_epoch_ms, t.id))
                .collect()
        };
        entries.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        entries.into_iter().map(|(_, _, id)| id).collect()
    }

    pub fn create_tab_group(
        &mut self,
        tab_id: TabId,
        name: String,
        color: TabGroupColor,
    ) -> Option<u64> {
        let (ws_idx, tab_idx) = self.find_tab_location(tab_id)?;
        let group_id = self.alloc_group_id();
        let trimmed = name.trim();
        let final_name = if trimmed.is_empty() {
            "Grup".to_string()
        } else {
            trimmed.to_string()
        };
        let ws = &mut self.workspaces[ws_idx];
        ws.groups.push(TabGroup {
            id: group_id,
            name: final_name,
            color,
            collapsed: false,
        });
        ws.tabs[tab_idx].group_id = Some(group_id);
        prune_empty_groups(ws);
        Some(group_id)
    }

    pub fn set_tab_group(&mut self, tab_id: TabId, group_id: Option<u64>) -> bool {
        let Some((ws_idx, tab_idx)) = self.find_tab_location(tab_id) else {
            return false;
        };
        let ws = &mut self.workspaces[ws_idx];
        if group_id.is_some_and(|gid| !ws.groups.iter().any(|g| g.id == gid)) {
            return false;
        }
        if ws.tabs[tab_idx].pinned && group_id.is_some() {
            return false;
        }
        let prev_group = ws.tabs[tab_idx].group_id;
        ws.tabs[tab_idx].group_id = group_id;

        if !ws.tabs[tab_idx].pinned {
            let pinned_count = ws.tabs.iter().filter(|t| t.pinned).count();
            if let Some(target_gid) = group_id {
                if let Some(last_member_idx) = ws
                    .tabs
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|&(i, t)| i != tab_idx && !t.pinned && t.group_id == Some(target_gid))
                    .map(|(i, _)| i)
                {
                    let tab = ws.tabs.remove(tab_idx);
                    let insert_idx = if tab_idx < last_member_idx {
                        last_member_idx
                    } else {
                        last_member_idx + 1
                    }
                    .clamp(pinned_count, ws.tabs.len());
                    ws.tabs.insert(insert_idx, tab);
                }
            } else if let Some(old_gid) = prev_group {
                if let Some(last_remaining_idx) = ws
                    .tabs
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|&(i, t)| i != tab_idx && !t.pinned && t.group_id == Some(old_gid))
                    .map(|(i, _)| i)
                {
                    if tab_idx < last_remaining_idx {
                        let tab = ws.tabs.remove(tab_idx);
                        let insert_idx = last_remaining_idx.clamp(pinned_count, ws.tabs.len());
                        ws.tabs.insert(insert_idx, tab);
                    }
                }
            }
        }
        prune_empty_groups(ws);
        true
    }

    pub fn toggle_group_collapsed(&mut self, group_id: u64) -> Option<bool> {
        for ws in &mut self.workspaces {
            if let Some(group) = ws.groups.iter_mut().find(|g| g.id == group_id) {
                group.collapsed = !group.collapsed;
                return Some(group.collapsed);
            }
        }
        None
    }

    pub fn rename_tab_group(&mut self, group_id: u64, name: String) -> bool {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return false;
        }
        for ws in &mut self.workspaces {
            if let Some(group) = ws.groups.iter_mut().find(|g| g.id == group_id) {
                group.name = trimmed.to_string();
                return true;
            }
        }
        false
    }

    pub fn recolor_tab_group(&mut self, group_id: u64, color: TabGroupColor) -> bool {
        for ws in &mut self.workspaces {
            if let Some(group) = ws.groups.iter_mut().find(|g| g.id == group_id) {
                group.color = color;
                return true;
            }
        }
        false
    }

    pub fn tabs_in_group(&self, group_id: u64) -> Vec<TabId> {
        self.workspaces
            .iter()
            .flat_map(|ws| ws.tabs.iter())
            .filter(|t| t.group_id == Some(group_id))
            .map(|t| t.id)
            .collect()
    }

    pub fn ungroup_tab_group(&mut self, group_id: u64) -> usize {
        let mut count = 0usize;
        for ws in &mut self.workspaces {
            let mut touched = false;
            for tab in &mut ws.tabs {
                if tab.group_id == Some(group_id) {
                    tab.group_id = None;
                    count += 1;
                    touched = true;
                }
            }
            if touched {
                prune_empty_groups(ws);
            }
        }
        count
    }

    pub fn group_by_id(&self, group_id: u64) -> Option<&TabGroup> {
        self.workspaces
            .iter()
            .flat_map(|ws| ws.groups.iter())
            .find(|g| g.id == group_id)
    }

    pub fn active_workspace_groups(&self) -> &[TabGroup] {
        &self.active_workspace().groups
    }

    /// Finds duplicate tabs in the active workspace by normalized URL, keeping the focused or
    /// most recently active instance and never returning pinned, `form_dirty`, `playing_audio`,
    /// or `anvil://` internal tabs.
    pub fn find_duplicate_tab_ids(&self) -> Vec<TabId> {
        let ws = self.active_workspace();
        let focused = self.focused_tab_id();
        let mut buckets: HashMap<String, Vec<&TabState>> = HashMap::new();
        for tab in &ws.tabs {
            if canonical_internal_url(&tab.url).is_some()
                || tab.url.eq_ignore_ascii_case("about:blank")
            {
                continue;
            }
            let key = normalize_duplicate_url(&tab.url);
            buckets.entry(key).or_default().push(tab);
        }

        let mut dup_set = HashSet::new();
        for group in buckets.into_values() {
            if group.len() < 2 {
                continue;
            }
            let keeper_id = group
                .iter()
                .max_by(|a, b| {
                    (a.id == focused)
                        .cmp(&(b.id == focused))
                        .then_with(|| a.last_active_epoch_ms.cmp(&b.last_active_epoch_ms))
                        .then_with(|| b.id.cmp(&a.id))
                })
                .map(|t| t.id)
                .unwrap_or(0);
            for tab in group {
                if tab.id == keeper_id
                    || tab.pinned
                    || tab.form_dirty
                    || tab.playing_audio
                    || tab.active_download
                {
                    continue;
                }
                dup_set.insert(tab.id);
            }
        }

        ws.tabs
            .iter()
            .filter(|t| dup_set.contains(&t.id))
            .map(|t| t.id)
            .collect()
    }

    pub fn set_split_ratio(&mut self, ratio: f32) {
        let Some(ref mut split) = self.active_workspace_mut().split else {
            return;
        };
        if !ratio.is_finite() {
            if !split.ratio.is_finite() {
                split.ratio = DEFAULT_SPLIT_RATIO;
            }
            return;
        }
        split.ratio = ratio.clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO);
    }

    pub fn focus_split_pane(&mut self, pane: SplitPane) {
        let ws = self.active_workspace_mut();
        let Some(mut split) = ws.split else {
            return;
        };
        split.focused = pane;
        ws.split = Some(split);
        ws.active_tab = split.tab_for_pane(pane);
    }

    pub fn swap_split_panes(&mut self) -> bool {
        let ws = self.active_workspace_mut();
        let Some(mut split) = ws.split else {
            return false;
        };
        std::mem::swap(&mut split.left, &mut split.right);
        split.focused = match split.focused {
            SplitPane::Left => SplitPane::Right,
            SplitPane::Right => SplitPane::Left,
        };
        ws.split = Some(split);
        true
    }

    pub fn close_split_pane(&mut self, pane: SplitPane, now_ms: u64) -> bool {
        let ws = self.active_workspace_mut();
        let Some(split) = ws.split.take() else {
            return false;
        };
        let (closed_id, keep_id) = match pane {
            SplitPane::Left => (split.left, split.right),
            SplitPane::Right => (split.right, split.left),
        };
        ws.active_tab = keep_id;
        demote_if_active(ws, closed_id, now_ms);
        promote_tab_active(ws, keep_id, now_ms);
        true
    }

    /// Switches active workspace and returns IDs of previously live tabs in the old workspace
    /// that are now background candidates for grace-period sleep.
    pub fn switch_workspace(&mut self, ws_id: WorkspaceId, now_ms: u64) -> Vec<TabId> {
        if ws_id == self.active_workspace {
            return Vec::new();
        }
        let Some(new_idx) = self.workspaces.iter().position(|ws| ws.id == ws_id) else {
            return Vec::new();
        };

        let old_idx = self.active_workspace_index();
        let live_candidates =
            demote_workspace_tabs_on_switch(&mut self.workspaces[old_idx], now_ms);

        self.active_workspace = ws_id;
        activate_visible_tabs(&mut self.workspaces[new_idx], now_ms);
        live_candidates
    }

    pub fn add_workspace(&mut self, name: impl Into<String>, now_ms: u64) -> WorkspaceId {
        let raw = name.into();
        let trimmed = raw.trim();
        let final_name = if trimmed.is_empty() {
            DEFAULT_WORKSPACE_FALLBACK_NAME
        } else {
            trimmed
        };
        self.push_new_workspace(final_name, TabLifecycleState::Sleeping, now_ms)
    }

    pub fn rename_workspace(&mut self, ws_id: WorkspaceId, name: impl Into<String>) -> bool {
        let raw = name.into();
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return false;
        }
        let Some(ws) = self.workspaces.iter_mut().find(|w| w.id == ws_id) else {
            return false;
        };
        ws.name = trimmed.to_string();
        ws.badge = make_workspace_badge(trimmed);
        true
    }

    pub fn delete_workspace(&mut self, ws_id: WorkspaceId, now_ms: u64) -> bool {
        if self.workspaces.len() <= 1 {
            return false;
        }
        let Some(idx) = self.workspaces.iter().position(|w| w.id == ws_id) else {
            return false;
        };
        self.workspaces.remove(idx);
        self.closed_tabs.retain(|rec| rec.workspace_id != ws_id);

        if self.active_workspace == ws_id {
            let next_idx = idx.min(self.workspaces.len() - 1);
            self.active_workspace = self.workspaces[next_idx].id;
            activate_visible_tabs(&mut self.workspaces[next_idx], now_ms);
        }
        true
    }

    pub fn move_tab_to_workspace(
        &mut self,
        tab_id: TabId,
        target_ws: WorkspaceId,
        now_ms: u64,
    ) -> bool {
        let Some((src_idx, tab_idx)) = self.find_tab_location(tab_id) else {
            return false;
        };
        let Some(dst_idx) = self.workspaces.iter().position(|w| w.id == target_ws) else {
            return false;
        };
        if src_idx == dst_idx {
            return false;
        }

        let src_is_active = self.workspaces[src_idx].id == self.active_workspace;
        let mut tab = self.workspaces[src_idx].tabs.remove(tab_idx);
        tab.group_id = None;

        if self.workspaces[src_idx].tabs.is_empty() {
            let _ = self.spawn_replacement_tab(src_idx, src_is_active, now_ms);
        } else {
            let src_ws = &mut self.workspaces[src_idx];
            cleanup_after_tab_removal(src_ws, tab_id, tab_idx, src_is_active, now_ms);
        }
        prune_empty_groups(&mut self.workspaces[src_idx]);

        // The moved tab is not immediately focused in the destination workspace.
        if tab.lifecycle == TabLifecycleState::Active {
            tab.lifecycle = TabLifecycleState::BackgroundLive;
            tab.last_active_epoch_ms = now_ms;
        }
        let dst_ws = &mut self.workspaces[dst_idx];
        if tab.pinned {
            let pinned_count = dst_ws.tabs.iter().filter(|t| t.pinned).count();
            dst_ws.tabs.insert(pinned_count, tab);
        } else {
            dst_ws.tabs.push(tab);
        }
        true
    }

    pub fn serialize_with_clean_flag(&self, clean_shutdown: bool) -> std::io::Result<Vec<u8>> {
        let mut sanitized = self.clone();
        sanitized.sanitize_for_save();
        sanitized.clean_shutdown = clean_shutdown;
        serde_json::to_vec_pretty(&sanitized)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))
    }

    pub fn save_with_clean_flag(&self, path: &Path, clean_shutdown: bool) -> std::io::Result<()> {
        if path.is_dir() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "session destination path is a directory",
            ));
        }
        let bytes = self.serialize_with_clean_flag(clean_shutdown)?;
        atomic_write_bytes(path, &bytes)
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        self.save_with_clean_flag(path, true)
    }

    /// Inspects `session.json` and returns `Some(recovered)` ONLY when `clean_shutdown == false`
    /// and the saved session contained at least one non-pinned, non-home tab.
    pub fn peek_unclean_recovery(path: &Path) -> Option<BrowserSession> {
        let raw = std::fs::read_to_string(path).ok()?;
        let stripped = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
        let mut session: Self = serde_json::from_str(stripped).ok()?;
        if session.clean_shutdown {
            return None;
        }
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        session.sanitize_cold_start(now_ms);
        let has_recoverable_tab = session.workspaces.iter().any(|ws| {
            ws.tabs.iter().any(|tab| {
                !tab.pinned
                    && canonical_internal_url(&tab.url) != Some(HOME_PAGE_URL)
                    && !tab.url.eq_ignore_ascii_case("about:blank")
            })
        });
        has_recoverable_tab.then_some(session)
    }

    /// Loads `session.json`, stripping any UTF-8 BOM, sanitizing corrupt invariants,
    /// clearing transient flags, and waking only the active workspace's visible tabs.
    pub fn load_cold_start(path: &Path, now_ms: u64) -> std::io::Result<Self> {
        let raw = std::fs::read_to_string(path)?;
        let stripped = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
        let mut session: Self = serde_json::from_str(stripped)
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        session.sanitize_cold_start(now_ms);
        Ok(session)
    }

    /// Loads workspace definitions (IDs, names, badges, active workspace) from `path` when
    /// available, preserving any pinned tabs in each workspace alongside a clean startup tab
    /// (`start_url` on the active workspace, `DEFAULT_NEW_TAB_URL` sleeping on inactive workspaces).
    /// Falls back to `new_default` when `path` is missing or invalid.
    /// Preserves previous closed tabs and pushes the previous session's open non-pinned tabs onto
    /// `closed_tabs` so `Ctrl+Shift+T` can restore them after an app restart.
    pub fn load_workspaces_fresh_start(
        path: &Path,
        start_url: &str,
        default_zoom: f64,
        now_ms: u64,
    ) -> Self {
        Self::load_workspaces_fresh_start_ex(path, start_url, default_zoom, now_ms, true)
    }

    /// Variant of [`Self::load_workspaces_fresh_start`] allowing callers to opt out of preserving
    /// previous closed/open tabs in `closed_tabs` (e.g. when `clear_history_on_exit` is enabled).
    pub fn load_workspaces_fresh_start_ex(
        path: &Path,
        start_url: &str,
        default_zoom: f64,
        now_ms: u64,
        preserve_closed_tabs: bool,
    ) -> Self {
        let safe_zoom = sanitize_zoom_factor(default_zoom);
        let mut session = Self::load_cold_start(path, now_ms)
            .unwrap_or_else(|_| Self::new_default(now_ms));
        let active_ws_id = session.active_workspace;
        let prev_focused_tab_id = session.focused_tab_id();

        if !preserve_closed_tabs {
            session.closed_tabs.clear();
        } else {
            let is_meaningful_url = |url: &str| {
                let trimmed = url.trim();
                !trimmed.is_empty()
                    && !trimmed.eq_ignore_ascii_case(DEFAULT_NEW_TAB_URL)
                    && !trimmed.eq_ignore_ascii_case("about:blank")
            };
            let to_closed_record = |workspace_id: WorkspaceId, tab: &TabState| ClosedTabRecord {
                workspace_id,
                url: tab.url.clone(),
                title: tab.title.clone(),
                pinned: false,
                history: tab.history.clone(),
                scroll_y: tab.scroll_y,
                zoom_factor: tab.zoom_factor,
            };

            let mut inactive_ws_records = Vec::new();
            let mut active_ws_other_records = Vec::new();
            let mut active_ws_focused_record = None;

            for ws in &session.workspaces {
                for tab in &ws.tabs {
                    if tab.pinned || !is_meaningful_url(&tab.url) {
                        continue;
                    }
                    let rec = to_closed_record(ws.id, tab);
                    if ws.id != active_ws_id {
                        inactive_ws_records.push(rec);
                    } else if tab.id == prev_focused_tab_id {
                        active_ws_focused_record = Some(rec);
                    } else {
                        active_ws_other_records.push(rec);
                    }
                }
            }

            for rec in inactive_ws_records {
                session.push_closed_tab(rec);
            }
            for rec in active_ws_other_records {
                session.push_closed_tab(rec);
            }
            if let Some(rec) = active_ws_focused_record {
                session.push_closed_tab(rec);
            }
        }

        let max_pinned_id = session
            .workspaces
            .iter()
            .flat_map(|w| w.tabs.iter().filter(|t| t.pinned).map(|t| t.id))
            .max()
            .unwrap_or(0);
        let mut next_tab_id: TabId = max_pinned_id.saturating_add(1).max(1);
        for ws in &mut session.workspaces {
            let is_active = ws.id == active_ws_id;
            let mut preserved_tabs: Vec<TabState> = ws
                .tabs
                .drain(..)
                .filter(|t| t.pinned)
                .map(|mut pinned_tab| {
                    pinned_tab.lifecycle = TabLifecycleState::Sleeping;
                    pinned_tab.playing_audio = false;
                    pinned_tab.active_download = false;
                    pinned_tab.is_loading = false;
                    pinned_tab.crashed = false;
                    pinned_tab.form_dirty = false;
                    pinned_tab.last_active_epoch_ms = now_ms;
                    pinned_tab
                })
                .collect();

            let tab_id = next_tab_id;
            next_tab_id = next_tab_id.saturating_add(1);
            let url = if is_active {
                start_url.to_string()
            } else {
                DEFAULT_NEW_TAB_URL.to_string()
            };
            let title_override = if url == HOME_PAGE_URL {
                Some(DEFAULT_NEW_TAB_TITLE.to_string())
            } else {
                None
            };
            let lifecycle = if is_active {
                TabLifecycleState::Active
            } else {
                TabLifecycleState::Sleeping
            };
            let mut tab = build_tab(tab_id, url, title_override, false, lifecycle, now_ms);
            tab.zoom_factor = safe_zoom;
            preserved_tabs.push(tab);
            ws.tabs = preserved_tabs;
            ws.active_tab = tab_id;
            ws.split = None;
            prune_empty_groups(ws);
        }
        session.next_tab_id = next_tab_id;
        session
    }

    fn alloc_tab_id(&mut self) -> TabId {
        let mut candidate = self.next_tab_id.max(1);
        if self.tab(candidate).is_some() {
            candidate = 1;
            while self.tab(candidate).is_some() {
                candidate = candidate.checked_add(1).expect("tab ID space exhausted");
            }
        }
        self.next_tab_id = candidate.checked_add(1).unwrap_or(1);
        candidate
    }

    fn alloc_workspace_id(&mut self) -> WorkspaceId {
        let mut candidate = self.next_workspace_id.max(1);
        if self.workspaces.iter().any(|w| w.id == candidate) {
            candidate = 1;
            while self.workspaces.iter().any(|w| w.id == candidate) {
                candidate = candidate
                    .checked_add(1)
                    .expect("workspace ID space exhausted");
            }
        }
        self.next_workspace_id = candidate.checked_add(1).unwrap_or(1);
        candidate
    }

    fn alloc_group_id(&mut self) -> u64 {
        let exists = |session: &Self, id: u64| {
            session
                .workspaces
                .iter()
                .any(|w| w.groups.iter().any(|g| g.id == id))
        };
        let mut candidate = self.next_group_id.max(1);
        if exists(self, candidate) {
            candidate = 1;
            while exists(self, candidate) {
                candidate = candidate
                    .checked_add(1)
                    .expect("group ID space exhausted");
            }
        }
        self.next_group_id = candidate.checked_add(1).unwrap_or(1);
        candidate
    }

    fn spawn_replacement_tab(
        &mut self,
        ws_idx: usize,
        is_active_ws: bool,
        now_ms: u64,
    ) -> TabId {
        let repl_id = self.alloc_tab_id();
        let lifecycle = if is_active_ws {
            TabLifecycleState::Active
        } else {
            TabLifecycleState::Sleeping
        };
        let replacement = build_tab(
            repl_id,
            DEFAULT_NEW_TAB_URL.to_string(),
            Some(DEFAULT_NEW_TAB_TITLE.to_string()),
            false,
            lifecycle,
            now_ms,
        );
        let ws = &mut self.workspaces[ws_idx];
        ws.tabs.push(replacement);
        ws.active_tab = repl_id;
        ws.split = None;
        repl_id
    }

    fn push_new_workspace(
        &mut self,
        name: &str,
        initial_lifecycle: TabLifecycleState,
        now_ms: u64,
    ) -> WorkspaceId {
        let ws_id = self.alloc_workspace_id();
        let tab_id = self.alloc_tab_id();
        let initial_tab = build_tab(
            tab_id,
            DEFAULT_NEW_TAB_URL.to_string(),
            Some(DEFAULT_NEW_TAB_TITLE.to_string()),
            false,
            initial_lifecycle,
            now_ms,
        );
        self.workspaces.push(Workspace {
            id: ws_id,
            name: name.to_string(),
            badge: make_workspace_badge(name),
            tabs: vec![initial_tab],
            active_tab: tab_id,
            split: None,
            groups: Vec::new(),
        });
        ws_id
    }

    fn active_workspace_index(&self) -> usize {
        self.workspaces
            .iter()
            .position(|ws| ws.id == self.active_workspace)
            .unwrap_or(0)
    }

    fn find_tab_location(&self, tab_id: TabId) -> Option<(usize, usize)> {
        for (ws_idx, ws) in self.workspaces.iter().enumerate() {
            if let Some(tab_idx) = ws.tabs.iter().position(|t| t.id == tab_id) {
                return Some((ws_idx, tab_idx));
            }
        }
        None
    }

    fn push_closed_tab(&mut self, record: ClosedTabRecord) {
        self.closed_tabs.push(record);
        if self.closed_tabs.len() > MAX_CLOSED_TABS {
            let excess = self.closed_tabs.len() - MAX_CLOSED_TABS;
            self.closed_tabs.drain(0..excess);
        }
    }

    fn sanitize_for_save(&mut self) {
        for ws in &mut self.workspaces {
            for tab in &mut ws.tabs {
                sanitize_tab_metrics(tab);
            }
            ws.split = ws.split.map(|mut split| {
                split.ratio = sanitize_split_ratio(split.ratio);
                split
            });
        }
        for rec in &mut self.closed_tabs {
            sanitize_closed_tab_record(rec);
        }
        if self.closed_tabs.len() > MAX_CLOSED_TABS {
            let excess = self.closed_tabs.len() - MAX_CLOSED_TABS;
            self.closed_tabs.drain(0..excess);
        }
    }

    fn sanitize_cold_start(&mut self, now_ms: u64) {
        if self.workspaces.is_empty() {
            *self = Self::new_default(now_ms);
            return;
        }
        for rec in &mut self.closed_tabs {
            sanitize_closed_tab_record(rec);
        }
        if self.closed_tabs.len() > MAX_CLOSED_TABS {
            let excess = self.closed_tabs.len() - MAX_CLOSED_TABS;
            self.closed_tabs.drain(0..excess);
        }

        let mut reserved_ws_ids: HashSet<WorkspaceId> = self
            .workspaces
            .iter()
            .map(|w| w.id)
            .filter(|&id| id != 0)
            .collect();
        let mut reserved_tab_ids: HashSet<TabId> = self
            .workspaces
            .iter()
            .flat_map(|w| w.tabs.iter().map(|t| t.id))
            .filter(|&id| id != 0)
            .collect();

        let mut ws_cursor = reserved_ws_ids
            .iter()
            .copied()
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .unwrap_or(1);
        let mut tab_cursor = reserved_tab_ids
            .iter()
            .copied()
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .unwrap_or(1);

        let mut seen_ws_ids = HashSet::new();
        let mut seen_tab_ids = HashSet::new();

        for ws in &mut self.workspaces {
            if ws.id == 0 || !seen_ws_ids.insert(ws.id) {
                ws.id = next_unused_id(&mut ws_cursor, &mut reserved_ws_ids);
                seen_ws_ids.insert(ws.id);
            }

            let trimmed = ws.name.trim();
            if trimmed.is_empty() {
                ws.name = DEFAULT_WORKSPACE_FALLBACK_NAME.to_string();
            } else if trimmed.len() != ws.name.len() {
                ws.name = trimmed.to_string();
            }
            ws.badge = make_workspace_badge(&ws.name);

            for tab in &mut ws.tabs {
                if tab.id == 0 || !seen_tab_ids.insert(tab.id) {
                    tab.id = next_unused_id(&mut tab_cursor, &mut reserved_tab_ids);
                    seen_tab_ids.insert(tab.id);
                }
                sanitize_tab_metrics(tab);
                tab.playing_audio = false;
                tab.active_download = false;
                tab.is_loading = false;
                tab.tls_valid = None;
                tab.crashed = false;
                tab.form_dirty = false;
                tab.lifecycle = TabLifecycleState::Sleeping;
            }

            if ws.tabs.is_empty() {
                let repl_id = next_unused_id(&mut tab_cursor, &mut reserved_tab_ids);
                seen_tab_ids.insert(repl_id);
                ws.tabs.push(build_tab(
                    repl_id,
                    DEFAULT_NEW_TAB_URL.to_string(),
                    Some(DEFAULT_NEW_TAB_TITLE.to_string()),
                    false,
                    TabLifecycleState::Sleeping,
                    now_ms,
                ));
            }

            ws.split = ws.split.and_then(|mut split| {
                let left_exists = ws.tabs.iter().any(|t| t.id == split.left);
                let right_exists = ws.tabs.iter().any(|t| t.id == split.right);
                if split.left == split.right || !left_exists || !right_exists {
                    None
                } else {
                    split.ratio = sanitize_split_ratio(split.ratio);
                    Some(split)
                }
            });

            if let Some(split) = ws.split {
                ws.active_tab = split.tab_for_pane(split.focused);
            } else if !ws.tabs.iter().any(|t| t.id == ws.active_tab) {
                ws.active_tab = ws.tabs[0].id;
            }

            let mut seen_group_ids = HashSet::new();
            ws.groups.retain(|g| g.id != 0 && seen_group_ids.insert(g.id));
            for group in &mut ws.groups {
                let trimmed = group.name.trim();
                if trimmed.is_empty() {
                    group.name = "Grup".to_string();
                } else if trimmed.len() != group.name.len() {
                    group.name = trimmed.to_string();
                }
            }
            for tab in &mut ws.tabs {
                if tab
                    .group_id
                    .is_some_and(|gid| !seen_group_ids.contains(&gid))
                {
                    tab.group_id = None;
                }
            }
            prune_empty_groups(ws);
        }

        if !self.workspaces.iter().any(|w| w.id == self.active_workspace) {
            self.active_workspace = self.workspaces[0].id;
        }

        let max_ws_id = self.workspaces.iter().map(|w| w.id).max().unwrap_or(0);
        self.next_workspace_id = match max_ws_id.checked_add(1) {
            Some(next) => self.next_workspace_id.max(next).max(1),
            None => ws_cursor,
        };

        let max_tab_id = self
            .workspaces
            .iter()
            .flat_map(|w| w.tabs.iter().map(|t| t.id))
            .max()
            .unwrap_or(0);
        self.next_tab_id = match max_tab_id.checked_add(1) {
            Some(next) => self.next_tab_id.max(next).max(1),
            None => tab_cursor,
        };

        let max_group_id = self
            .workspaces
            .iter()
            .flat_map(|w| w.groups.iter().map(|g| g.id))
            .max()
            .unwrap_or(0);
        self.next_group_id = match max_group_id.checked_add(1) {
            Some(next) => self.next_group_id.max(next).max(1),
            None => 1,
        };

        let active_idx = self.active_workspace_index();
        activate_visible_tabs(&mut self.workspaces[active_idx], now_ms);
    }
}

fn next_unused_id(candidate: &mut u64, used: &mut HashSet<u64>) -> u64 {
    let mut id = (*candidate).max(1);
    if used.contains(&id) {
        id = 1;
        while used.contains(&id) {
            id = id.checked_add(1).expect("u64 ID space exhausted");
        }
    }
    used.insert(id);
    *candidate = id.checked_add(1).unwrap_or(1);
    id
}

fn sanitize_closed_tab_record(rec: &mut ClosedTabRecord) {
    rec.url = normalize_url(std::mem::take(&mut rec.url));
    rec.title = resolve_title(&rec.url, &rec.title);
    rec.history.sanitize(&rec.url);
    rec.zoom_factor = sanitize_zoom_factor(rec.zoom_factor);
    if !rec.scroll_y.is_finite() || rec.scroll_y < 0.0 {
        rec.scroll_y = 0.0;
    }
}

fn sanitize_tab_metrics(tab: &mut TabState) {
    tab.url = normalize_url(std::mem::take(&mut tab.url));
    tab.title = resolve_title(&tab.url, &tab.title);
    tab.history.sanitize(&tab.url);
    tab.zoom_factor = sanitize_zoom_factor(tab.zoom_factor);
    if !tab.scroll_y.is_finite() || tab.scroll_y < 0.0 {
        tab.scroll_y = 0.0;
    }
}

fn sanitize_zoom_factor(zoom: f64) -> f64 {
    if !zoom.is_finite() || zoom <= 0.0 {
        DEFAULT_ZOOM_FACTOR
    } else {
        zoom.clamp(MIN_ZOOM_FACTOR, MAX_ZOOM_FACTOR)
    }
}

fn sanitize_split_ratio(ratio: f32) -> f32 {
    if ratio.is_finite() {
        ratio.clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO)
    } else {
        DEFAULT_SPLIT_RATIO
    }
}

fn demote_workspace_tabs_on_switch(ws: &mut Workspace, now_ms: u64) -> Vec<TabId> {
    let mut live_candidates = Vec::new();
    for tab in &mut ws.tabs {
        match tab.lifecycle {
            TabLifecycleState::Active => {
                tab.lifecycle = TabLifecycleState::BackgroundLive;
                tab.last_active_epoch_ms = now_ms;
                live_candidates.push(tab.id);
            }
            TabLifecycleState::BackgroundLive => {
                live_candidates.push(tab.id);
            }
            TabLifecycleState::Sleeping => {}
        }
    }
    live_candidates
}

fn visible_tab_ids_for(ws: &Workspace) -> Vec<TabId> {
    match ws.split {
        Some(split) => vec![split.left, split.right],
        None => vec![ws.active_tab],
    }
}

fn place_opened_tab_in_workspace(
    ws: &mut Workspace,
    tab: TabState,
    is_active_ws: bool,
    now_ms: u64,
) {
    let tab_id = tab.id;
    if tab.pinned {
        let pinned_count = ws.tabs.iter().filter(|t| t.pinned).count();
        ws.tabs.insert(pinned_count, tab);
    } else {
        ws.tabs.push(tab);
    }

    if let Some(mut split) = ws.split {
        let replaced = match split.focused {
            SplitPane::Left => {
                let prev = split.left;
                split.left = tab_id;
                prev
            }
            SplitPane::Right => {
                let prev = split.right;
                split.right = tab_id;
                prev
            }
        };
        ws.split = Some(split);
        ws.active_tab = tab_id;
        demote_if_active(ws, replaced, now_ms);
    } else {
        let prev = ws.active_tab;
        ws.active_tab = tab_id;
        demote_if_active(ws, prev, now_ms);
    }

    if is_active_ws {
        promote_tab_active(ws, tab_id, now_ms);
    }
}

fn cleanup_after_tab_removal(
    ws: &mut Workspace,
    removed_id: TabId,
    removed_idx: usize,
    is_active_ws: bool,
    now_ms: u64,
) -> TabId {
    if let Some(split) = ws.split {
        if split.contains(removed_id) {
            let survivor_id = split.other(removed_id);
            ws.split = None;
            ws.active_tab = survivor_id;
            if is_active_ws {
                promote_tab_active(ws, survivor_id, now_ms);
            }
            return survivor_id;
        }
        if ws.active_tab == removed_id {
            ws.active_tab = split.tab_for_pane(split.focused);
        }
        return ws.active_tab;
    }

    if ws.active_tab == removed_id {
        let next_idx = removed_idx.min(ws.tabs.len() - 1);
        let next_id = ws.tabs[next_idx].id;
        ws.active_tab = next_id;
        if is_active_ws {
            promote_tab_active(ws, next_id, now_ms);
        }
    }
    ws.active_tab
}

fn activate_visible_tabs(ws: &mut Workspace, now_ms: u64) {
    for id in visible_tab_ids_for(ws) {
        promote_tab_active(ws, id, now_ms);
    }
}

fn promote_tab_active(ws: &mut Workspace, tab_id: TabId, now_ms: u64) {
    if let Some(tab) = ws.tabs.iter_mut().find(|t| t.id == tab_id) {
        tab.lifecycle = TabLifecycleState::Active;
        tab.last_active_epoch_ms = now_ms;
    }
}

fn demote_if_active(ws: &mut Workspace, tab_id: TabId, now_ms: u64) {
    if let Some(tab) = ws.tabs.iter_mut().find(|t| t.id == tab_id) {
        if tab.lifecycle == TabLifecycleState::Active {
            tab.lifecycle = TabLifecycleState::BackgroundLive;
            tab.last_active_epoch_ms = now_ms;
        }
    }
}

fn build_tab(
    id: TabId,
    raw_url: String,
    title_override: Option<String>,
    pinned: bool,
    lifecycle: TabLifecycleState,
    now_ms: u64,
) -> TabState {
    let url = normalize_url(raw_url);
    let title = match title_override {
        Some(t) => resolve_title(&url, &t),
        None => resolve_title(&url, ""),
    };
    TabState {
        id,
        history: NavHistory::new(url.clone()),
        url,
        title,
        pinned,
        playing_audio: false,
        active_download: false,
        blocked_count: 0,
        scroll_y: 0.0,
        zoom_factor: 1.0,
        preview_path: None,
        favicon_path: None,
        muted: false,
        is_loading: false,
        tls_valid: None,
        crashed: false,
        form_dirty: false,
        group_id: None,
        lifecycle,
        last_active_epoch_ms: now_ms,
    }
}

fn prune_empty_groups(ws: &mut Workspace) {
    let used: HashSet<u64> = ws.tabs.iter().filter_map(|t| t.group_id).collect();
    ws.groups.retain(|g| used.contains(&g.id));
}

fn normalize_duplicate_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Ok(parsed) = url::Url::parse(trimmed) {
        parsed.to_string()
    } else {
        trimmed.to_string()
    }
}

fn normalize_url(raw: String) -> String {
    sanitize_browser_url(&raw)
}

fn sanitize_browser_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return DEFAULT_NEW_TAB_URL.to_string();
    }
    if let Some(internal) = canonical_internal_url(trimmed) {
        return internal.to_string();
    }
    if trimmed.eq_ignore_ascii_case("about:blank") {
        return "about:blank".to_string();
    }
    if trimmed
        .get(.."view-source:".len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("view-source:"))
    {
        let inner = trimmed["view-source:".len()..].trim();
        if let Ok(parsed) = url::Url::parse(inner) {
            if matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some() {
                return format!("view-source:{parsed}");
            }
        }
        return DEFAULT_NEW_TAB_URL.to_string();
    }
    if let Ok(parsed) = url::Url::parse(trimmed) {
        match parsed.scheme() {
            "http" | "https" if parsed.host_str().is_some() => {
                return trimmed.to_string();
            }
            "file" => {
                return parsed.into();
            }
            _ => {}
        }
    }
    DEFAULT_NEW_TAB_URL.to_string()
}

fn resolve_title(url: &str, raw_title: &str) -> String {
    let trimmed = raw_title.trim();
    if !trimmed.is_empty() {
        trimmed.to_string()
    } else if url == DEFAULT_NEW_TAB_URL {
        DEFAULT_NEW_TAB_TITLE.to_string()
    } else {
        url.to_string()
    }
}

fn make_workspace_badge(name: &str) -> String {
    let trimmed = name.trim();
    let Some(first) = trimmed.chars().next() else {
        return "W".to_string();
    };
    if first == 'i' || trimmed.starts_with("I\u{0307}") {
        "İ".to_string()
    } else {
        first.to_uppercase().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "anvil_browser_session_test_{label}_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn default_workspaces_and_initial_lifecycle_states() {
        let session = BrowserSession::new_default(1_000);
        assert_eq!(session.workspaces().len(), 3);
        assert_eq!(session.workspaces()[0].name, "Genel");
        assert_eq!(session.workspaces()[0].badge, "G");
        assert_eq!(session.workspaces()[1].name, "Video / Flow");
        assert_eq!(session.workspaces()[1].badge, "V");
        assert_eq!(session.workspaces()[2].name, "Oyun");
        assert_eq!(session.workspaces()[2].badge, "O");

        assert_eq!(session.active_workspace_id(), session.workspaces()[0].id);
        let active_ws = session.active_workspace();
        assert_eq!(active_ws.tabs.len(), 1);
        assert_eq!(active_ws.tabs[0].url, DEFAULT_NEW_TAB_URL);
        assert_eq!(active_ws.tabs[0].title, DEFAULT_NEW_TAB_TITLE);
        assert_eq!(active_ws.tabs[0].lifecycle, TabLifecycleState::Active);
        assert_eq!(session.focused_tab_id(), active_ws.tabs[0].id);
        assert_eq!(session.visible_tab_ids(), vec![active_ws.tabs[0].id]);

        for ws in &session.workspaces()[1..] {
            assert_eq!(ws.tabs.len(), 1);
            assert_eq!(ws.tabs[0].lifecycle, TabLifecycleState::Sleeping);
        }
    }

    #[test]
    fn closing_last_tab_spawns_replacement_and_closing_split_pane_collapses() {
        let mut session = BrowserSession::new_default(1_000);
        let initial_id = session.active_workspace().active_tab;
        session.record_navigation(initial_id, "https://example.com", "Example");
        session.tab_mut(initial_id).unwrap().preview_path = Some("preview1.jpg".into());

        // Closing the only tab spawns a fresh New Tab instead of leaving an empty workspace.
        let outcome = session.close_tab(initial_id, 2_000).unwrap();
        assert_eq!(outcome.closed_id, initial_id);
        assert_eq!(outcome.preview_to_delete.as_deref(), Some("preview1.jpg"));
        let repl_id = outcome.spawned_replacement.expect("replacement tab expected");
        assert_ne!(repl_id, initial_id);
        assert_eq!(outcome.new_active_tab, repl_id);
        assert_eq!(session.active_workspace().tabs.len(), 1);
        assert_eq!(session.active_workspace().active_tab, repl_id);
        assert_eq!(session.tab(repl_id).unwrap().url, DEFAULT_NEW_TAB_URL);
        assert_eq!(session.tab(repl_id).unwrap().title, DEFAULT_NEW_TAB_TITLE);
        assert_eq!(
            session.tab(repl_id).unwrap().lifecycle,
            TabLifecycleState::Active
        );

        // Open a second tab, enter Split View, and close either pane (left, then re-split and close right).
        let second_id = session.open_tab("https://rust-lang.org", 3_000);
        assert!(session.toggle_split_view(3_500));
        assert_eq!(session.visible_tab_ids().len(), 2);

        let left_id = session.active_workspace().split.unwrap().left;
        let right_id = session.active_workspace().split.unwrap().right;
        assert_ne!(left_id, right_id);
        assert!(left_id == second_id || right_id == second_id);

        let split_outcome = session.close_tab(left_id, 4_000).unwrap();
        assert_eq!(split_outcome.spawned_replacement, None);
        assert_eq!(split_outcome.new_active_tab, right_id);
        assert!(session.active_workspace().split.is_none());
        assert_eq!(session.active_workspace().active_tab, right_id);
        assert_eq!(session.focused_tab_id(), right_id);
        assert_eq!(
            session.tab(right_id).unwrap().lifecycle,
            TabLifecycleState::Active
        );

        // Also verify closing the right pane collapses cleanly to the surviving left tab.
        let third_id = session.open_tab("https://docs.rs", 4_100);
        assert!(session.toggle_split_view(4_200));
        let split2 = session.active_workspace().split.unwrap();
        let right_outcome = session.close_tab(split2.right, 4_300).unwrap();
        assert_eq!(right_outcome.new_active_tab, split2.left);
        assert!(session.active_workspace().split.is_none());
        assert_eq!(session.focused_tab_id(), split2.left);
        assert!(session.tab(third_id).is_some() || right_outcome.closed_id == third_id);

        // Closing non-existent tab ID returns None without panicking.
        assert!(session.close_tab(999_999, 5_000).is_none());
    }

    #[test]
    fn split_view_toggle_ratio_clamping_focus_and_open_in_split() {
        let mut session = BrowserSession::new_default(1_000);
        let t1 = session.active_workspace().active_tab;

        // With 1 tab, toggle_split_view spawns a fresh second tab.
        assert!(session.toggle_split_view(1_100));
        let split = session.active_workspace().split.expect("split active");
        assert_eq!(split.left, t1);
        assert_ne!(split.right, t1);
        assert!((split.ratio - 0.5).abs() < 1e-6);
        assert_eq!(session.active_workspace().tabs.len(), 2);
        assert_eq!(
            session.tab(split.left).unwrap().lifecycle,
            TabLifecycleState::Active
        );
        assert_eq!(
            session.tab(split.right).unwrap().lifecycle,
            TabLifecycleState::Active
        );
        assert_eq!(session.visible_tab_ids(), vec![split.left, split.right]);

        // Ratio clamping and NaN/inf handling.
        session.set_split_ratio(0.10);
        assert!((session.active_workspace().split.unwrap().ratio - 0.30).abs() < 1e-6);
        session.set_split_ratio(0.95);
        assert!((session.active_workspace().split.unwrap().ratio - 0.70).abs() < 1e-6);
        session.set_split_ratio(0.45);
        session.set_split_ratio(f32::NAN);
        assert!((session.active_workspace().split.unwrap().ratio - 0.45).abs() < 1e-6);
        session.set_split_ratio(f32::INFINITY);
        assert!((session.active_workspace().split.unwrap().ratio - 0.45).abs() < 1e-6);

        // Focus switching keeps active_tab synced.
        session.focus_split_pane(SplitPane::Right);
        assert_eq!(session.focused_tab_id(), split.right);
        assert_eq!(session.active_workspace().active_tab, split.right);

        // Toggling off keeps focused pane active and marks the other BackgroundLive.
        assert!(!session.toggle_split_view(1_200));
        assert!(session.active_workspace().split.is_none());
        assert_eq!(session.active_workspace().active_tab, split.right);
        assert_eq!(
            session.tab(split.right).unwrap().lifecycle,
            TabLifecycleState::Active
        );
        assert_eq!(
            session.tab(split.left).unwrap().lifecycle,
            TabLifecycleState::BackgroundLive
        );

        // open_tab_in_split places a third tab into the right pane alongside active tab.
        let t3 = session.open_tab("https://labs.google", 1_300);
        assert!(session.activate_tab(t1, 1_400));
        assert!(session.open_tab_in_split(t3, 1_500));
        let split2 = session.active_workspace().split.unwrap();
        assert_eq!(split2.left, t1);
        assert_eq!(split2.right, t3);
        assert_eq!(session.focused_tab_id(), t3);
        assert!(session.open_tab_in_split(t1, 1_600));
        assert_eq!(session.focused_tab_id(), t1);
        assert!(!session.open_tab_in_split(999_999, 1_700));
    }

    #[test]
    fn nav_history_push_dedup_back_forward_truncate_and_cap() {
        let mut hist = NavHistory::new("about:blank");
        assert!(!hist.can_go_back());
        assert!(!hist.can_go_forward());
        assert_eq!(hist.current(), "about:blank");

        // Consecutive duplicate ignored.
        hist.push_url("about:blank");
        assert_eq!(hist.entries.len(), 1);

        hist.push_url("https://a.example");
        hist.push_url("https://b.example");
        hist.push_url("https://b.example");
        assert_eq!(hist.entries.len(), 3);
        assert!(hist.can_go_back());
        assert!(!hist.can_go_forward());

        assert_eq!(hist.go_back(), Some("https://a.example"));
        assert!(hist.can_go_forward());
        assert_eq!(hist.go_forward(), Some("https://b.example"));
        assert_eq!(hist.go_back(), Some("https://a.example"));

        // Pushing after go_back truncates forward entries.
        hist.push_url("https://c.example");
        assert!(!hist.can_go_forward());
        assert_eq!(
            hist.entries,
            vec!["about:blank", "https://a.example", "https://c.example"]
        );
        assert_eq!(hist.current(), "https://c.example");

        // Bounded cap (<= 100 entries).
        for i in 0..150 {
            hist.push_url(format!("https://site-{i}.example"));
        }
        assert!(hist.entries.len() <= 100);
        assert_eq!(hist.current(), "https://site-149.example");
    }

    #[test]
    fn reopen_pin_and_reorder_tabs() {
        let mut session = BrowserSession::new_default(1_000);
        let t1 = session.active_workspace().active_tab;
        let t2 = session.open_tab("https://two.example", 1_100);
        session.record_navigation(t2, "https://two.example", "Two");
        assert!(session.toggle_pin(t2));
        assert!(session.tab(t2).unwrap().pinned);
        assert!(!session.toggle_pin(888_888));

        // Closing default empty about:blank does NOT push to closed_tabs.
        session.close_tab(t1, 1_200);
        assert_eq!(session.active_workspace().tabs.len(), 1);

        // Close non-empty pinned tab t2 -> spawns replacement, and reopen restores t2.
        session.close_tab(t2, 1_300);
        let reopened = session.reopen_closed_tab(1_400).expect("should reopen t2");
        assert_eq!(session.tab(reopened).unwrap().url, "https://two.example");
        assert_eq!(session.tab(reopened).unwrap().title, "Two");
        assert!(session.tab(reopened).unwrap().pinned);
        assert!(session.reopen_closed_tab(1_500).is_none());

        // Bounded closed_tabs stack (max 25).
        for i in 0..30 {
            let tid = session.open_tab(format!("https://closed-{i}.example"), 1_550 + i);
            session.close_tab(tid, 1_550 + i);
        }
        let mut reopened_count = 0;
        while session.reopen_closed_tab(1_600).is_some() {
            reopened_count += 1;
        }
        assert_eq!(reopened_count, MAX_CLOSED_TABS);

        // Reorder tabs & reject out-of-bounds or clamped no-op moves.
        let t3 = session.open_tab("https://three.example", 1_600);
        let count = session.active_workspace().tabs.len();
        assert!(!session.reorder_tab(0, count));
        assert!(!session.reorder_tab(count, 0));
        // Sole pinned tab at index 0 clamps back to 0 (no actual movement).
        assert!(!session.reorder_tab(0, count - 1));
        assert!(session.reorder_tab(1, count - 1));
        assert_ne!(
            session.active_workspace().tabs[0].id,
            session.active_workspace().tabs[count - 1].id
        );
        assert!(session.tab(t3).is_some());
    }

    #[test]
    fn workspace_switching_turkish_badges_delete_and_move_tab() {
        let mut session = BrowserSession::new_default(1_000);
        let ws_genel = session.workspaces()[0].id;
        let ws_video = session.workspaces()[1].id;
        let t_g1 = session.workspaces()[0].tabs[0].id;
        let t_g2 = session.open_tab("https://example.org", 1_100);

        // Switch from Genel -> Video / Flow returns live tabs of Genel.
        let live_from_genel = session.switch_workspace(ws_video, 1_200);
        assert_eq!(live_from_genel.len(), 2);
        assert!(live_from_genel.contains(&t_g1));
        assert!(live_from_genel.contains(&t_g2));
        assert_eq!(
            session.tab(t_g1).unwrap().lifecycle,
            TabLifecycleState::BackgroundLive
        );
        assert_eq!(
            session.tab(t_g2).unwrap().lifecycle,
            TabLifecycleState::BackgroundLive
        );
        let t_v1 = session.active_workspace().active_tab;
        assert_eq!(
            session.tab(t_v1).unwrap().lifecycle,
            TabLifecycleState::Active
        );

        // Turkish UTF-8 workspace badges without byte slicing panics.
        let ws_is = session.add_workspace("İş", 1_300);
        let ws_santiye = session.add_workspace("Şantiye", 1_310);
        let ws_empty = session.add_workspace("   ", 1_320);
        assert_eq!(
            session.workspaces().iter().find(|w| w.id == ws_is).unwrap().badge,
            "İ"
        );
        assert_eq!(
            session
                .workspaces()
                .iter()
                .find(|w| w.id == ws_santiye)
                .unwrap()
                .badge,
            "Ş"
        );
        assert!(
            !session
                .workspaces()
                .iter()
                .find(|w| w.id == ws_empty)
                .unwrap()
                .badge
                .is_empty()
        );
        assert!(session.rename_workspace(ws_empty, "Üretim"));
        assert_eq!(
            session
                .workspaces()
                .iter()
                .find(|w| w.id == ws_empty)
                .unwrap()
                .badge,
            "Ü"
        );
        assert!(!session.rename_workspace(ws_empty, "   "));

        // Moving the last tab out of Video / Flow spawns replacement in source.
        assert!(session.move_tab_to_workspace(t_v1, ws_genel, 1_400));
        let video_ws = session
            .workspaces()
            .iter()
            .find(|w| w.id == ws_video)
            .unwrap();
        assert_eq!(video_ws.tabs.len(), 1);
        assert_ne!(video_ws.tabs[0].id, t_v1);
        assert_eq!(video_ws.tabs[0].lifecycle, TabLifecycleState::Active);

        // Moving a Split View tab out of source collapses source Split View.
        let _ = session.switch_workspace(ws_genel, 1_500);
        assert!(session.toggle_split_view(1_600));
        let split_left = session.active_workspace().split.unwrap().left;
        let split_right = session.active_workspace().split.unwrap().right;
        assert!(session.move_tab_to_workspace(split_left, ws_is, 1_700));
        assert!(session.active_workspace().split.is_none());
        assert_eq!(session.active_workspace().active_tab, split_right);

        // Delete all workspaces except 1; deleting the last must fail.
        let all_ids: Vec<WorkspaceId> = session.workspaces().iter().map(|w| w.id).collect();
        for id in &all_ids[..all_ids.len() - 1] {
            assert!(session.delete_workspace(*id, 1_800));
        }
        assert_eq!(session.workspaces().len(), 1);
        let remaining_id = session.workspaces()[0].id;
        assert!(!session.delete_workspace(remaining_id, 1_900));
    }

    #[test]
    fn save_and_cold_start_restores_sleeping_tabs_and_sanitizes_corrupt_state() {
        let dir = temp_dir("cold_start");
        let path = dir.join("session.json");

        let mut session = BrowserSession::new_default(1_000);
        let t1 = session.active_workspace().active_tab;
        session.record_navigation(t1, "https://one.example", "One");
        let t2 = session.open_tab("https://two.example", 1_100);
        session.record_navigation(t2, "https://two.example", "Two");
        session.tab_mut(t1).unwrap().playing_audio = true;
        session.tab_mut(t2).unwrap().active_download = true;
        assert!(session.activate_tab(t1, 1_150));
        assert!(session.toggle_split_view(1_200));
        let t3 = session.open_tab("https://three.example", 1_300);
        assert!(session.activate_tab(t1, 1_400));

        session.save(&path).unwrap();
        let restored = BrowserSession::load_cold_start(&path, 5_000).unwrap();

        let visible = restored.visible_tab_ids();
        assert_eq!(visible.len(), 2);
        for ws in restored.workspaces() {
            for tab in &ws.tabs {
                assert!(!tab.playing_audio);
                assert!(!tab.active_download);
                if ws.id == restored.active_workspace_id() && visible.contains(&tab.id) {
                    assert_eq!(tab.lifecycle, TabLifecycleState::Active);
                } else {
                    assert_eq!(tab.lifecycle, TabLifecycleState::Sleeping);
                }
            }
        }
        assert_eq!(
            restored.tab(t3).unwrap().lifecycle,
            TabLifecycleState::Sleeping
        );

        // Write corrupt/dangling split JSON with UTF-8 BOM and verify sanitization.
        let corrupt_path = dir.join("corrupt_session.json");
        let corrupt_json = "\u{feff}{\
            \"workspaces\":[\
                {\"id\":1,\"name\":\"   \",\"badge\":\"\",\"tabs\":[],\"active_tab\":999,\"split\":{\"left\":1,\"right\":999,\"ratio\":9.5,\"focused\":\"Right\"}},\
                {\"id\":2,\"name\":\"İş\",\"badge\":\"X\",\"tabs\":[{\"id\":10,\"url\":\"\",\"title\":\"\",\"history\":{\"entries\":[],\"index\":42},\"pinned\":false,\"playing_audio\":true,\"active_download\":true,\"blocked_count\":0,\"scroll_y\":-5.0,\"zoom_factor\":0.0,\"preview_path\":null,\"lifecycle\":\"Active\",\"last_active_epoch_ms\":10},{\"id\":11,\"url\":\"https://ok.example\",\"title\":\"OK\",\"history\":{\"entries\":[\"https://ok.example\"],\"index\":0},\"pinned\":false,\"playing_audio\":false,\"active_download\":false,\"blocked_count\":0,\"scroll_y\":0.0,\"zoom_factor\":1.0,\"preview_path\":null,\"lifecycle\":\"Active\",\"last_active_epoch_ms\":10}],\"active_tab\":777,\"split\":{\"left\":10,\"right\":11,\"ratio\":0.1,\"focused\":\"Right\"}}\
            ],\
            \"active_workspace\":9999,\
            \"next_tab_id\":1,\
            \"next_workspace_id\":1\
        }";
        std::fs::write(&corrupt_path, corrupt_json).unwrap();

        let sanitized = BrowserSession::load_cold_start(&corrupt_path, 9_000).unwrap();
        assert_eq!(sanitized.workspaces().len(), 2);
        assert_eq!(sanitized.active_workspace_id(), sanitized.workspaces()[0].id);
        assert!(sanitized.workspaces()[0].split.is_none());
        let valid_split = sanitized.workspaces()[1]
            .split
            .expect("valid split should survive with clamped ratio");
        assert!((valid_split.ratio - 0.30).abs() < 1e-6);
        assert_eq!(sanitized.workspaces()[1].active_tab, 11);

        for ws in sanitized.workspaces() {
            assert!(!ws.tabs.is_empty());
            assert!(ws.tabs.iter().any(|t| t.id == ws.active_tab));
            for tab in &ws.tabs {
                assert!(!tab.playing_audio);
                assert!(!tab.active_download);
                assert!(!tab.history.entries.is_empty());
                assert!(tab.history.index < tab.history.entries.len());
                assert!(tab.zoom_factor > 0.0);
                assert!(tab.scroll_y >= 0.0);
            }
        }
        // New IDs allocated after sanitization must not collide.
        let mut s2 = sanitized;
        let new_tab = s2.open_tab("https://fresh.example", 9_100);
        assert!(new_tab > 11);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn regression_u64_max_ids_do_not_overflow_or_collide() {
        let dir = temp_dir("u64_max");
        let path = dir.join("u64_max_session.json");
        let max_u64 = u64::MAX;

        // Corrupt JSON containing u64::MAX workspace & tab IDs, duplicate u64::MAX IDs,
        // and next_*_id = u64::MAX.
        let json = format!(
            "{{\
                \"workspaces\":[\
                    {{\"id\":{max_u64},\"name\":\"Bir\",\"badge\":\"B\",\"tabs\":[{{\"id\":{max_u64},\"url\":\"https://a.example\",\"title\":\"A\",\"history\":{{\"entries\":[\"https://a.example\"],\"index\":0}},\"pinned\":false,\"playing_audio\":false,\"active_download\":false,\"blocked_count\":0,\"scroll_y\":0.0,\"zoom_factor\":1.0,\"preview_path\":null,\"lifecycle\":\"Active\",\"last_active_epoch_ms\":1}}],\"active_tab\":{max_u64},\"split\":null}},\
                    {{\"id\":{max_u64},\"name\":\"İki\",\"badge\":\"İ\",\"tabs\":[{{\"id\":{max_u64},\"url\":\"https://b.example\",\"title\":\"B\",\"history\":{{\"entries\":[\"https://b.example\"],\"index\":0}},\"pinned\":false,\"playing_audio\":false,\"active_download\":false,\"blocked_count\":0,\"scroll_y\":0.0,\"zoom_factor\":1.0,\"preview_path\":null,\"lifecycle\":\"Active\",\"last_active_epoch_ms\":1}}],\"active_tab\":{max_u64},\"split\":null}}\
                ],\
                \"active_workspace\":{max_u64},\
                \"next_tab_id\":{max_u64},\
                \"next_workspace_id\":{max_u64}\
            }}"
        );
        std::fs::write(&path, json).unwrap();

        let mut session = BrowserSession::load_cold_start(&path, 1_000).unwrap();
        assert_eq!(session.workspaces().len(), 2);
        assert_ne!(session.workspaces()[0].id, session.workspaces()[1].id);
        let t1 = session.workspaces()[0].tabs[0].id;
        let t2 = session.workspaces()[1].tabs[0].id;
        assert_ne!(t1, t2);
        assert!(t1 >= 1 && t2 >= 1);

        // Subsequent allocations must not panic or collide with existing IDs.
        let t3 = session.open_tab("https://c.example", 2_000);
        assert_ne!(t3, t1);
        assert_ne!(t3, t2);
        let ws3 = session.add_workspace("Üç", 2_100);
        assert_ne!(ws3, session.workspaces()[0].id);
        assert_ne!(ws3, session.workspaces()[1].id);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn regression_nav_history_oob_and_usize_max_cursor() {
        let mut hist_max = NavHistory {
            entries: vec!["https://only.example".to_string()],
            index: usize::MAX,
        };
        assert!(!hist_max.can_go_forward());
        assert!(!hist_max.can_go_back());
        assert_eq!(hist_max.go_forward(), None);
        assert_eq!(hist_max.go_back(), None);
        assert_eq!(hist_max.current(), "https://only.example");

        let mut hist_oob = NavHistory {
            entries: vec![
                "https://first.example".to_string(),
                "https://second.example".to_string(),
            ],
            index: 999,
        };
        assert!(!hist_oob.can_go_forward());
        assert!(hist_oob.can_go_back());
        assert_eq!(hist_oob.go_back(), Some("https://first.example"));
        assert_eq!(hist_oob.index, 0);
        assert!(hist_oob.can_go_forward());
        assert_eq!(hist_oob.go_forward(), Some("https://second.example"));
    }

    #[test]
    fn regression_last_active_epoch_updates_on_demote_and_move() {
        let mut session = BrowserSession::new_default(1_000);
        let ws_genel = session.workspaces()[0].id;
        let ws_video = session.workspaces()[1].id;
        let t1 = session.active_workspace().active_tab;

        // Switching to a newly opened tab at t=50_000 updates t1's last_active_epoch_ms on demote.
        let t2 = session.open_tab("https://two.example", 50_000);
        assert_eq!(
            session.tab(t1).unwrap().lifecycle,
            TabLifecycleState::BackgroundLive
        );
        assert_eq!(session.tab(t1).unwrap().last_active_epoch_ms, 50_000);

        // Activating t1 at 60_000 and then activating t2 at 90_000 updates t1's timestamp to 90_000.
        assert!(session.activate_tab(t1, 60_000));
        assert!(session.activate_tab(t2, 90_000));
        assert_eq!(session.tab(t1).unwrap().last_active_epoch_ms, 90_000);

        // Moving active tab t2 to another workspace at 120_000 demotes it with timestamp 120_000.
        assert!(session.move_tab_to_workspace(t2, ws_video, 120_000));
        assert_eq!(
            session.tab(t2).unwrap().lifecycle,
            TabLifecycleState::BackgroundLive
        );
        assert_eq!(session.tab(t2).unwrap().last_active_epoch_ms, 120_000);

        // Switching workspace back updates active tab timestamps cleanly.
        let _ = session.switch_workspace(ws_video, 130_000);
        assert_eq!(session.active_workspace_id(), ws_video);
        let _ = session.switch_workspace(ws_genel, 140_000);
        assert_eq!(session.active_workspace_id(), ws_genel);
    }

    #[test]
    fn regression_turkish_lowercase_i_and_nfd_badge() {
        let mut session = BrowserSession::new_default(1_000);
        let ws_is = session.add_workspace("iş", 1_100);
        let ws_izleme = session.add_workspace("izleme", 1_110);
        let ws_nfd = session.add_workspace("i\u{0307}şlem", 1_120);
        let ws_isik = session.add_workspace("Işık", 1_130);

        assert_eq!(
            session.workspaces().iter().find(|w| w.id == ws_is).unwrap().badge,
            "İ"
        );
        assert_eq!(
            session
                .workspaces()
                .iter()
                .find(|w| w.id == ws_izleme)
                .unwrap()
                .badge,
            "İ"
        );
        assert_eq!(
            session
                .workspaces()
                .iter()
                .find(|w| w.id == ws_nfd)
                .unwrap()
                .badge,
            "İ"
        );
        assert_eq!(
            session
                .workspaces()
                .iter()
                .find(|w| w.id == ws_isik)
                .unwrap()
                .badge,
            "I"
        );
    }

    #[test]
    fn regression_reopen_closed_tab_switches_to_original_workspace() {
        let mut session = BrowserSession::new_default(1_000);
        let ws_genel = session.workspaces()[0].id;
        let ws_video = session.workspaces()[1].id;

        let closed_target = session.open_tab("https://labs.google/fx", 1_100);
        session.record_navigation(closed_target, "https://labs.google/fx", "Google Flow");
        assert!(session.close_tab(closed_target, 1_200).is_some());

        // Switch to Video / Flow, then reopen closed tab from Genel at t=5_000.
        let _ = session.switch_workspace(ws_video, 2_000);
        let video_active = session.active_workspace().active_tab;
        assert_eq!(
            session.tab(video_active).unwrap().lifecycle,
            TabLifecycleState::Active
        );

        let reopened = session
            .reopen_closed_tab(5_000)
            .expect("should reopen closed tab in Genel");
        assert_eq!(session.active_workspace_id(), ws_genel);
        assert_eq!(session.focused_tab_id(), reopened);
        assert_eq!(
            session.tab(reopened).unwrap().lifecycle,
            TabLifecycleState::Active
        );
        assert_eq!(session.tab(reopened).unwrap().url, "https://labs.google/fx");
        assert_eq!(
            session.tab(video_active).unwrap().lifecycle,
            TabLifecycleState::BackgroundLive
        );
        assert_eq!(
            session.tab(video_active).unwrap().last_active_epoch_ms,
            5_000
        );
    }

    #[test]
    fn regression_zoom_clamp_safe_schemes_and_non_finite_save_guard() {
        let dir = temp_dir("sanitize_save");
        let path = dir.join("sanitized.json");

        let mut session = BrowserSession::new_default(1_000);
        let t1 = session.active_workspace().active_tab;
        assert!(session.toggle_split_view(1_100));

        // Inject extreme zoom, non-finite scroll/zoom/ratio, and unsafe schemes directly into history.
        {
            let tab = session.tab_mut(t1).unwrap();
            tab.zoom_factor = f64::NAN;
            tab.scroll_y = f64::INFINITY;
            tab.history.entries = vec![
                "https://safe.example".to_string(),
                "javascript:alert(1)".to_string(),
                "file:///C:/Windows/System32/cmd.exe".to_string(),
                "data:text/html,<h1>x</h1>".to_string(),
                "vbscript:msgbox(1)".to_string(),
            ];
            tab.history.index = 2;
        }
        session.active_workspace_mut().split.as_mut().unwrap().ratio = f32::NAN;

        // Unsafe navigation falls back to about:blank.
        session.record_navigation(t1, "javascript:alert(document.cookie)", "XSS");
        assert_eq!(session.tab(t1).unwrap().url, DEFAULT_NEW_TAB_URL);

        // Saving with non-finite floats must produce valid JSON that loads cleanly.
        session.save(&path).unwrap();
        let restored = BrowserSession::load_cold_start(&path, 2_000).unwrap();
        let restored_t1 = restored.tab(t1).unwrap();
        assert_eq!(restored_t1.zoom_factor, 1.0);
        assert_eq!(restored_t1.scroll_y, 0.0);
        assert!((restored.active_workspace().split.unwrap().ratio - 0.5).abs() < 1e-6);
        assert!(restored_t1
            .history
            .entries
            .iter()
            .all(|e| e == "https://safe.example"
                || e == "file:///C:/Windows/System32/cmd.exe"
                || e == DEFAULT_NEW_TAB_URL));

        // Verify zoom clamping bounds 0.25..=5.0 on cold start.
        let zoom_path = dir.join("zoom.json");
        let mut s_low = BrowserSession::new_default(1_000);
        let z_low = s_low.active_workspace().active_tab;
        let z_high = s_low.open_tab("https://zoom.example", 1_100);
        s_low.tab_mut(z_low).unwrap().zoom_factor = 0.05;
        s_low.tab_mut(z_high).unwrap().zoom_factor = 20.0;
        s_low.save(&zoom_path).unwrap();
        let s_loaded = BrowserSession::load_cold_start(&zoom_path, 2_000).unwrap();
        assert!((s_loaded.tab(z_low).unwrap().zoom_factor - 0.25).abs() < 1e-9);
        assert!((s_loaded.tab(z_high).unwrap().zoom_factor - 5.0).abs() < 1e-9);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn anvil_home_and_about_blank_urls_and_favicon_path_roundtrip() {
        assert_eq!(DEFAULT_NEW_TAB_URL, "anvil://home");
        assert_eq!(sanitize_browser_url("anvil://home"), "anvil://home");
        assert_eq!(sanitize_browser_url("  ANVIL://HOME  "), "anvil://home");
        assert_eq!(sanitize_browser_url("about:blank"), "about:blank");
        assert_eq!(sanitize_browser_url("  ABOUT:BLANK "), "about:blank");
        assert_eq!(sanitize_browser_url("javascript:alert(1)"), "anvil://home");

        let dir = temp_dir("favicon_home");
        let path = dir.join("session.json");
        let mut session = BrowserSession::new_default(1_000);
        let t_home = session.active_workspace().active_tab;
        assert_eq!(session.tab(t_home).unwrap().url, "anvil://home");
        assert_eq!(session.tab(t_home).unwrap().favicon_path, None);

        let t_blank = session.open_tab("about:blank", 1_100);
        assert_eq!(session.tab(t_blank).unwrap().url, "about:blank");

        let t_web = session.open_tab("https://example.com/", 1_200);
        session.tab_mut(t_web).unwrap().favicon_path = Some("fav_1.png".to_string());
        session.save(&path).unwrap();

        let restored = BrowserSession::load_cold_start(&path, 2_000).unwrap();
        assert_eq!(restored.tab(t_home).unwrap().url, "anvil://home");
        assert_eq!(restored.tab(t_blank).unwrap().url, "about:blank");
        assert_eq!(
            restored.tab(t_web).unwrap().favicon_path.as_deref(),
            Some("fav_1.png")
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wave2_closed_tabs_persist_duplicate_pin_sort_and_internal_urls() {
        let dir = temp_dir("wave2_session");
        let path = dir.join("session.json");

        // All internal routes, file://, and view-source: survive sanitization.
        for route in [
            "anvil://home",
            "anvil://settings",
            "anvil://passwords",
            "anvil://history",
            "anvil://downloads",
            "anvil://crash",
        ] {
            assert_eq!(sanitize_browser_url(&route.to_ascii_uppercase()), route);
        }
        assert_eq!(
            sanitize_browser_url("file:///C:/Users/Test/index.html"),
            "file:///C:/Users/Test/index.html"
        );
        assert_eq!(
            sanitize_browser_url("view-source:https://example.com/a"),
            "view-source:https://example.com/a"
        );
        assert_eq!(
            sanitize_browser_url("view-source:javascript:alert(1)"),
            DEFAULT_NEW_TAB_URL
        );

        let mut session = BrowserSession::new_default(1_000);
        let t1 = session.active_workspace().active_tab;
        session.record_navigation(t1, "https://one.example", "One");
        let t2 = session.open_tab("https://two.example", 1_100);
        session.record_navigation(t2, "https://two.example/page2", "Two P2");
        {
            let tab = session.tab_mut(t2).unwrap();
            tab.scroll_y = 420.5;
            tab.zoom_factor = 1.25;
            tab.muted = true;
            tab.is_loading = true;
            tab.crashed = true;
            tab.form_dirty = true;
            tab.tls_valid = Some(true);
        }

        // Duplicate inserts immediately after source with deep-copied history/scroll/zoom.
        let dup = session.duplicate_tab(t2, 1_200).expect("duplicate should work");
        let ws_tabs: Vec<TabId> = session.active_workspace().tabs.iter().map(|t| t.id).collect();
        assert_eq!(ws_tabs, vec![t1, t2, dup]);
        assert_eq!(session.tab(dup).unwrap().history, session.tab(t2).unwrap().history);
        assert_eq!(session.tab(dup).unwrap().scroll_y, 420.5);
        assert_eq!(session.tab(dup).unwrap().zoom_factor, 1.25);

        // Pinning moves pinned tabs stably to the front.
        assert!(session.toggle_pin(dup));
        let ws_tabs_after_pin: Vec<TabId> =
            session.active_workspace().tabs.iter().map(|t| t.id).collect();
        assert_eq!(ws_tabs_after_pin, vec![dup, t1, t2]);
        assert!(session.toggle_pin(t2));
        let ws_tabs_two_pins: Vec<TabId> =
            session.active_workspace().tabs.iter().map(|t| t.id).collect();
        assert_eq!(ws_tabs_two_pins, vec![dup, t2, t1]);

        // Close t2 and persist; cold start retains closed_tabs (with history/scroll/zoom) and muted.
        session.close_tab(t2, 1_300);
        session.save(&path).unwrap();

        let mut restored = BrowserSession::load_cold_start(&path, 5_000).unwrap();
        let reopened = restored
            .reopen_closed_tab(5_100)
            .expect("closed_tabs must survive cold start");
        let reopened_tab = restored.tab(reopened).unwrap();
        assert_eq!(reopened_tab.url, "https://two.example/page2");
        assert_eq!(reopened_tab.history.entries.len(), 2);
        assert_eq!(reopened_tab.scroll_y, 420.5);
        assert_eq!(reopened_tab.zoom_factor, 1.25);
        assert!(!reopened_tab.is_loading);
        assert!(!reopened_tab.crashed);
        assert!(!reopened_tab.form_dirty);
        assert_eq!(reopened_tab.tls_valid, None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wave4a_split_swap_close_and_can_reopen_closed_tab() {
        let mut s = BrowserSession::new_default(100);
        assert!(!s.can_reopen_closed_tab());
        let t1 = s.focused_tab_id();
        let t2 = s.open_tab("https://two.example/", 110);
        assert!(s.open_tab_in_split(t1, 120));
        let sp0 = s.active_workspace().split.expect("split active");
        assert_eq!((sp0.left, sp0.right), (t2, t1));

        assert!(s.swap_split_panes());
        let sp1 = s.active_workspace().split.expect("split swapped");
        assert_eq!((sp1.left, sp1.right), (t1, t2));

        assert!(s.close_split_pane(SplitPane::Left, 130));
        assert!(s.active_workspace().split.is_none());
        assert_eq!(s.focused_tab_id(), t2);

        s.close_tab(t2, 140);
        assert!(s.can_reopen_closed_tab());
        assert!(s.reopen_closed_tab(150).is_some());
    }

    #[test]
    fn wave1_pinned_first_invariant_enforced_across_reorder_reopen_move_and_duplicate() {
        let mut s = BrowserSession::new_default(100);
        let t1 = s.focused_tab_id();
        let t2 = s.open_tab("https://two.example/", 110);
        let t3 = s.open_tab("https://three.example/", 120);
        let t4 = s.open_tab("https://four.example/", 130);

        assert!(s.toggle_pin(t2));
        assert!(s.toggle_pin(t4));
        // Order: [t2(P), t4(P), t1, t3]
        let ids = |sess: &BrowserSession| -> Vec<TabId> {
            sess.active_workspace().tabs.iter().map(|t| t.id).collect()
        };
        assert_eq!(ids(&s), vec![t2, t4, t1, t3]);

        // Dragging pinned tab t2 past unpinned zone clamps to end of pinned zone (index 1).
        assert!(s.reorder_tab(0, 3));
        assert_eq!(ids(&s), vec![t4, t2, t1, t3]);

        // Dragging unpinned tab t3 into pinned zone (index 0) clamps to start of unpinned zone (index 2).
        assert!(s.reorder_tab(3, 0));
        assert_eq!(ids(&s), vec![t4, t2, t3, t1]);

        // Duplicating a pinned tab inserts the unpinned clone at/after pinned_count.
        let dup = s.duplicate_tab(t4, 140).expect("duplicate pinned");
        assert!(!s.tab(dup).unwrap().pinned);
        let order = ids(&s);
        assert_eq!(&order[..2], &[t4, t2]);
        assert_eq!(order[2], dup);

        // Closing and reopening a pinned tab places it at pinned_count (before unpinned tabs).
        s.close_tab(t2, 150);
        let reopened = s.reopen_closed_tab(160).expect("reopen pinned");
        assert!(s.tab(reopened).unwrap().pinned);
        let order_after_reopen = ids(&s);
        assert_eq!(&order_after_reopen[..2], &[t4, reopened]);

        // Moving a pinned tab to another workspace with existing unpinned tabs inserts it at front.
        let ws2_id = s.workspaces()[1].id;
        assert!(s.move_tab_to_workspace(reopened, ws2_id, 170));
        let ws2 = s.workspaces().iter().find(|w| w.id == ws2_id).unwrap();
        assert_eq!(ws2.tabs[0].id, reopened);
        assert!(ws2.tabs[0].pinned);
        assert!(!ws2.tabs[1].pinned);
    }

    #[test]
    fn wave1_load_workspaces_fresh_start_preserves_custom_workspaces_with_clean_tabs() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "anvil_ws_fresh_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.json");

        let mut s = BrowserSession::new_default(100);
        let custom_ws = s.add_workspace("Kodlama", 110);
        s.rename_workspace(s.workspaces()[0].id, "Ana");
        s.switch_workspace(custom_ws, 120);
        let _ = s.open_tab("https://docs.rs/", 130);
        let _ = s.toggle_split_view(140);
        s.save(&path).unwrap();

        let fresh = BrowserSession::load_workspaces_fresh_start(
            &path,
            "https://example.org/home",
            1.2,
            2_000,
        );
        assert_eq!(fresh.workspaces().len(), 4);
        assert_eq!(fresh.workspaces()[0].name, "Ana");
        assert_eq!(fresh.workspaces()[3].name, "Kodlama");
        assert_eq!(fresh.workspaces()[3].id, custom_ws);
        assert_eq!(fresh.active_workspace_id(), custom_ws);
        assert!(fresh.active_workspace().split.is_none());
        assert_eq!(fresh.active_workspace().tabs.len(), 1);
        let active_tab = fresh.tab(fresh.focused_tab_id()).unwrap();
        assert_eq!(active_tab.url, "https://example.org/home");
        assert!((active_tab.zoom_factor - 1.2).abs() < 0.001);
        assert_eq!(active_tab.lifecycle, TabLifecycleState::Active);
        for ws in fresh.workspaces() {
            assert_eq!(ws.tabs.len(), 1);
            if ws.id != custom_ws {
                assert_eq!(ws.tabs[0].lifecycle, TabLifecycleState::Sleeping);
                assert_eq!(ws.tabs[0].url, DEFAULT_NEW_TAB_URL);
            }
        }

        // Missing file falls back gracefully to default 3 workspaces with start_url.
        let missing = dir.join("nonexistent.json");
        let fallback =
            BrowserSession::load_workspaces_fresh_start(&missing, "https://fallback.test/", 1.0, 3_000);
        assert_eq!(fallback.workspaces().len(), 3);
        assert_eq!(
            fallback.tab(fallback.focused_tab_id()).unwrap().url,
            "https://fallback.test/"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_workspaces_fresh_start_preserves_pinned_tabs_across_workspaces() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "anvil_ws_fresh_pinned_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.json");

        let mut s = BrowserSession::new_default(100);
        let ws0 = s.workspaces()[0].id;
        let ws1 = s.workspaces()[1].id;
        let pin0 = s.open_tab("https://mail.example.com/", 110);
        let _unpinned0 = s.open_tab("https://ephemeral.example.com/", 115);
        assert!(s.toggle_pin(pin0));

        s.switch_workspace(ws1, 120);
        let pin1 = s.open_tab("https://calendar.example.com/", 125);
        let _unpinned1 = s.open_tab("https://news.example.com/", 130);
        assert!(s.toggle_pin(pin1));
        s.save(&path).unwrap();

        let fresh = BrowserSession::load_workspaces_fresh_start(
            &path,
            "https://home.example.org/",
            1.1,
            5_000,
        );
        assert_eq!(fresh.active_workspace_id(), ws1);

        // Active workspace preserves pinned tab first (sleeping) + fresh startup tab (active).
        let active_ws = fresh.active_workspace();
        assert_eq!(active_ws.tabs.len(), 2);
        assert!(active_ws.tabs[0].pinned);
        assert_eq!(active_ws.tabs[0].url, "https://calendar.example.com/");
        assert_eq!(active_ws.tabs[0].lifecycle, TabLifecycleState::Sleeping);
        assert!(!active_ws.tabs[1].pinned);
        assert_eq!(active_ws.tabs[1].url, "https://home.example.org/");
        assert_eq!(active_ws.tabs[1].lifecycle, TabLifecycleState::Active);
        assert_eq!(active_ws.active_tab, active_ws.tabs[1].id);

        // Inactive workspace 0 also preserves its pinned tab alongside its fresh sleeping tab.
        let w0 = fresh.workspaces().iter().find(|w| w.id == ws0).unwrap();
        assert_eq!(w0.tabs.len(), 2);
        assert!(w0.tabs[0].pinned);
        assert_eq!(w0.tabs[0].url, "https://mail.example.com/");
        assert_eq!(w0.tabs[0].lifecycle, TabLifecycleState::Sleeping);
        assert!(!w0.tabs[1].pinned);
        assert_eq!(w0.tabs[1].url, DEFAULT_NEW_TAB_URL);
        assert_eq!(w0.tabs[1].lifecycle, TabLifecycleState::Sleeping);

        // Workspace 2 had no pinned tabs, so it has only its fresh sleeping tab.
        let w2 = &fresh.workspaces()[2];
        assert_eq!(w2.tabs.len(), 1);
        assert!(!w2.tabs[0].pinned);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_workspaces_fresh_start_restores_previous_session_tabs_via_ctrl_shift_t_and_respects_clear_flag() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "anvil_ws_fresh_reopen_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.json");

        let mut s = BrowserSession::new_default(100);
        let ws0 = s.workspaces()[0].id;
        let ws1 = s.workspaces()[1].id;

        // 1. Earlier closed tab in ws0 before app exit.
        let earlier = s.open_tab("https://earlier-closed.example/doc", 105);
        s.tab_mut(earlier).unwrap().title = "Earlier Closed".to_string();
        s.close_tab(earlier, 108);

        // 2. Open tab in inactive workspace ws0 + pinned tab (pinned must NOT be duplicated in closed_tabs).
        let inactive_open = s.open_tab("https://inactive-ws.example/page", 110);
        s.tab_mut(inactive_open).unwrap().title = "Inactive WS Page".to_string();
        let pin0 = s.open_tab("https://pinned.example/", 112);
        assert!(s.toggle_pin(pin0));

        // 3. Switch to ws1 with 2 open non-pinned tabs: one background, one focused/active.
        s.switch_workspace(ws1, 120);
        let active_other = s.open_tab("https://active-ws-other.example/1", 125);
        s.tab_mut(active_other).unwrap().title = "Other Open Tab".to_string();
        let active_focused = s.open_tab("https://active-ws-focused.example/main", 130);
        {
            let t = s.tab_mut(active_focused).unwrap();
            t.title = "Focused Tab".to_string();
            t.scroll_y = 640.0;
            t.zoom_factor = 1.25;
            t.history.push_url("https://active-ws-focused.example/step2");
            t.url = "https://active-ws-focused.example/step2".to_string();
        }
        s.save(&path).unwrap();

        // Fresh start with preserve_closed_tabs = true (default):
        let mut fresh = BrowserSession::load_workspaces_fresh_start_ex(
            &path,
            "https://home.example.org/",
            1.0,
            5_000,
            true,
        );
        assert!(fresh.can_reopen_closed_tab());
        assert_eq!(fresh.closed_tabs().len(), 4);

        // First Ctrl+Shift+T restores the previously focused tab (with history/scroll/zoom).
        let r1 = fresh.reopen_closed_tab(5_100).expect("reopen focused");
        let t1 = fresh.tab(r1).unwrap();
        assert_eq!(t1.url, "https://active-ws-focused.example/step2");
        assert_eq!(t1.title, "Focused Tab");
        assert!((t1.scroll_y - 640.0).abs() < f64::EPSILON);
        assert!((t1.zoom_factor - 1.25).abs() < f64::EPSILON);
        assert_eq!(t1.history.entries.len(), 2);
        assert_eq!(fresh.active_workspace_id(), ws1);

        // Second Ctrl+Shift+T restores active workspace's other open tab.
        let r2 = fresh.reopen_closed_tab(5_200).expect("reopen active other");
        assert_eq!(fresh.tab(r2).unwrap().url, "https://active-ws-other.example/1");
        assert_eq!(fresh.active_workspace_id(), ws1);

        // Third Ctrl+Shift+T restores inactive workspace's open tab and switches to ws0.
        let r3 = fresh.reopen_closed_tab(5_300).expect("reopen inactive ws tab");
        assert_eq!(fresh.tab(r3).unwrap().url, "https://inactive-ws.example/page");
        assert_eq!(fresh.active_workspace_id(), ws0);

        // Fourth Ctrl+Shift+T restores the earlier closed tab from before app exit.
        let r4 = fresh.reopen_closed_tab(5_400).expect("reopen earlier closed");
        assert_eq!(fresh.tab(r4).unwrap().url, "https://earlier-closed.example/doc");

        // Stack is now empty (pinned & placeholder tabs were NOT pushed).
        assert!(fresh.reopen_closed_tab(5_500).is_none());

        // When clear_history_on_exit == true (preserve_closed_tabs == false), closed_tabs MUST be cleared.
        let cleared = BrowserSession::load_workspaces_fresh_start_ex(
            &path,
            "https://home.example.org/",
            1.0,
            6_000,
            false,
        );
        assert!(!cleared.can_reopen_closed_tab());
        assert!(cleared.closed_tabs().is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reorder_tab_returns_false_when_clamped_at_pinned_boundary() {
        let mut s = BrowserSession::new_default(100);
        let t1 = s.focused_tab_id();
        let t2 = s.open_tab("https://two.example/", 110);
        let t3 = s.open_tab("https://three.example/", 120);
        assert!(s.toggle_pin(t2));
        // Order: [t2(P), t1, t3]
        assert!(!s.reorder_tab(0, 2));
        assert!(!s.reorder_tab(1, 0));
        assert!(!s.reorder_tab(1, 1));
        // Real moves still return true.
        assert!(s.reorder_tab(2, 1));
        let ids: Vec<TabId> = s.active_workspace().tabs.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![t2, t3, t1]);
    }

    #[test]
    fn nav_history_jump_to_and_session_jump_history_work() {
        let mut hist = NavHistory::new("https://one.example/");
        hist.push_url("https://two.example/");
        hist.push_url("https://three.example/");
        assert_eq!(hist.index, 2);

        assert_eq!(hist.jump_to(0), Some("https://one.example/"));
        assert_eq!(hist.index, 0);
        assert_eq!(hist.current(), "https://one.example/");
        assert_eq!(hist.jump_to(2), Some("https://three.example/"));
        assert_eq!(hist.index, 2);
        assert_eq!(hist.jump_to(3), None);
        assert_eq!(hist.index, 2);

        let mut session = BrowserSession::new_default(100);
        let tid = session.focused_tab_id();
        session.record_navigation(tid, "https://a.example/", "A");
        session.record_navigation(tid, "https://b.example/", "B");
        session.record_navigation(tid, "https://c.example/", "C");

        // Entries: [anvil://home, https://a.example/, https://b.example/, https://c.example/]
        assert_eq!(
            session.jump_history(tid, 1),
            Some("https://a.example/".to_string())
        );
        assert_eq!(session.tab(tid).unwrap().url, "https://a.example/");
        assert_eq!(session.tab(tid).unwrap().history.index, 1);

        assert_eq!(
            session.jump_history(tid, 3),
            Some("https://c.example/".to_string())
        );
        assert_eq!(session.tab(tid).unwrap().url, "https://c.example/");
        assert_eq!(session.tab(tid).unwrap().history.index, 3);

        // Out-of-bounds index and missing tab return None without mutating state.
        assert_eq!(session.jump_history(tid, 99), None);
        assert_eq!(session.tab(tid).unwrap().history.index, 3);
        assert_eq!(session.jump_history(999_999, 0), None);
    }

    #[test]
    fn open_url_in_split_works_when_split_closed_and_when_split_open() {
        let mut s = BrowserSession::new_default(100);
        let t1 = s.focused_tab_id();
        s.record_navigation(t1, "https://one.example/", "One");

        // Split closed: t1 stays in Left, new tab opens in Right and becomes focused.
        let t2 = s.open_url_in_split("https://two.example/".to_string(), 200);
        let sp = s.active_workspace().split.expect("split should be active");
        assert_eq!(sp.left, t1);
        assert_eq!(sp.right, t2);
        assert_eq!(sp.focused, SplitPane::Right);
        assert!((sp.ratio - 0.5).abs() < 1e-6);
        assert_eq!(s.focused_tab_id(), t2);
        assert_eq!(s.tab(t1).unwrap().lifecycle, TabLifecycleState::Active);
        assert_eq!(s.tab(t2).unwrap().lifecycle, TabLifecycleState::Active);

        // Split already open with Right focused: new tab goes into unfocused Left pane, keeping Right intact!
        let t3 = s.open_url_in_split("https://three.example/".to_string(), 300);
        let sp2 = s.active_workspace().split.expect("split still active");
        assert_eq!(sp2.left, t3);
        assert_eq!(sp2.right, t2);
        assert_eq!(sp2.focused, SplitPane::Left);
        assert_eq!(s.focused_tab_id(), t3);
        assert_eq!(s.tab(t1).unwrap().lifecycle, TabLifecycleState::BackgroundLive);
        assert_eq!(s.tab(t2).unwrap().lifecycle, TabLifecycleState::Active);
        assert_eq!(s.tab(t3).unwrap().lifecycle, TabLifecycleState::Active);

        // Split open with Left focused: new tab goes into unfocused Right pane, keeping Left intact!
        let t4 = s.open_url_in_split("https://four.example/".to_string(), 400);
        let sp3 = s.active_workspace().split.expect("split still active");
        assert_eq!(sp3.left, t3);
        assert_eq!(sp3.right, t4);
        assert_eq!(sp3.focused, SplitPane::Right);
        assert_eq!(s.focused_tab_id(), t4);
        assert_eq!(s.tab(t2).unwrap().lifecycle, TabLifecycleState::BackgroundLive);
    }

    #[test]
    fn mru_tab_ids_orders_focused_first_then_last_active_desc_with_deterministic_tiebreak() {
        let mut s = BrowserSession::new_default(100);
        let t1 = s.focused_tab_id();
        let t2 = s.open_tab("https://two.example/", 200);
        let t3 = s.open_tab("https://three.example/", 300);
        let t4 = s.open_tab("https://four.example/", 400);

        // Set explicit timestamps including a tie between t2 and t3, and focus t1.
        s.activate_tab(t1, 500);
        s.tab_mut(t1).unwrap().last_active_epoch_ms = 50; // even with older timestamp, focused comes first
        s.tab_mut(t2).unwrap().last_active_epoch_ms = 300;
        s.tab_mut(t3).unwrap().last_active_epoch_ms = 300;
        s.tab_mut(t4).unwrap().last_active_epoch_ms = 400;

        assert_eq!(s.mru_tab_ids(false), vec![t1, t4, t2, t3]);

        // Cross-workspace MRU includes inactive workspace tabs.
        let ws2_tab = s.workspaces()[1].tabs[0].id;
        s.tab_mut(ws2_tab).unwrap().last_active_epoch_ms = 900;
        let all_mru = s.mru_tab_ids(true);
        assert_eq!(all_mru[0], t1);
        assert_eq!(all_mru[1], ws2_tab);
        assert!(all_mru.contains(&t4));
    }

    #[test]
    fn tab_groups_lifecycle_pruning_persistence_and_duplicate_finder() {
        // Color helpers
        assert_eq!(TabGroupColor::all().len(), 6);
        assert_eq!(TabGroupColor::Blue.label_tr(), "Mavi");
        assert_eq!(TabGroupColor::Blue.next(), TabGroupColor::Emerald);
        assert_eq!(TabGroupColor::Cyan.next(), TabGroupColor::Blue);

        let mut s = BrowserSession::new_default(100);
        let t1 = s.focused_tab_id();
        let t2 = s.open_tab("https://docs.rs/", 200);
        let t3 = s.open_tab("https://crates.io/", 300);

        let gid = s
            .create_tab_group(t2, "  Rust  ".to_string(), TabGroupColor::Amber)
            .expect("group created");
        assert_eq!(s.active_workspace_groups().len(), 1);
        assert_eq!(s.active_workspace_groups()[0].name, "Rust");
        assert_eq!(s.active_workspace_groups()[0].color, TabGroupColor::Amber);
        assert!(!s.active_workspace_groups()[0].collapsed);
        assert_eq!(s.tabs_in_group(gid), vec![t2]);

        assert!(s.set_tab_group(t3, Some(gid)));
        assert_eq!(s.tabs_in_group(gid), vec![t2, t3]);
        assert!(!s.set_tab_group(t3, Some(999_999)));

        assert_eq!(s.toggle_group_collapsed(gid), Some(true));
        assert_eq!(s.toggle_group_collapsed(gid), Some(false));
        assert_eq!(s.toggle_group_collapsed(999_999), None);

        assert!(s.rename_tab_group(gid, "Rust Docs".to_string()));
        assert!(!s.rename_tab_group(gid, "   ".to_string()));
        assert!(s.recolor_tab_group(gid, TabGroupColor::Violet));
        assert_eq!(s.active_workspace_groups()[0].name, "Rust Docs");
        assert_eq!(s.active_workspace_groups()[0].color, TabGroupColor::Violet);

        // Removing all tabs from group auto-prunes the empty group!
        assert!(s.set_tab_group(t2, None));
        assert_eq!(s.active_workspace_groups().len(), 1);
        assert!(s.set_tab_group(t3, None));
        assert!(s.active_workspace_groups().is_empty());

        // Duplicate finder: keeps focused/most-recent, never returns pinned/form_dirty/playing_audio/anvil://
        let mut s_dup = BrowserSession::new_default(100);
        let home1 = s_dup.focused_tab_id();
        let _home2 = s_dup.open_tab("anvil://home", 110);
        let d1 = s_dup.open_tab("https://example.com", 200);
        let d2 = s_dup.open_tab("https://EXAMPLE.COM/", 300);
        let d3 = s_dup.open_tab("https://example.com/", 400);
        let d_pin = s_dup.open_tab("https://example.com/", 150);
        let d_dirty = s_dup.open_tab("https://example.com/", 160);
        let d_audio = s_dup.open_tab("https://example.com/", 170);

        assert!(s_dup.toggle_pin(d_pin));
        s_dup.tab_mut(d_dirty).unwrap().form_dirty = true;
        s_dup.tab_mut(d_audio).unwrap().playing_audio = true;
        // Focus d2 so d2 is kept, and d1 + d3 are flagged as duplicates (d_pin, d_dirty, d_audio, home1/home2 excluded).
        assert!(s_dup.activate_tab(d2, 500));
        let dups = s_dup.find_duplicate_tab_ids();
        assert_eq!(dups, vec![d1, d3]);
        assert!(!dups.contains(&home1));
        assert!(!dups.contains(&d_pin));
        assert!(!dups.contains(&d_dirty));
        assert!(!dups.contains(&d_audio));
        assert!(s.tab(t1).is_some());
    }

    #[test]
    fn clean_shutdown_flag_and_peek_unclean_recovery() {
        let dir = temp_dir("crash_recovery");
        let path = dir.join("session.json");

        // 1. Clean shutdown -> peek_unclean_recovery returns None.
        let mut s = BrowserSession::new_default(100);
        let _t = s.open_tab("https://docs.rs/", 200);
        s.save_with_clean_flag(&path, true).unwrap();
        assert!(BrowserSession::peek_unclean_recovery(&path).is_none());

        // 2. Unclean shutdown with a real non-pinned non-home tab -> returns Some(recovered).
        s.save_with_clean_flag(&path, false).unwrap();
        let recovered = BrowserSession::peek_unclean_recovery(&path)
            .expect("unclean session with real tab should offer recovery");
        assert!(!recovered.clean_shutdown);
        assert!(recovered
            .active_workspace()
            .tabs
            .iter()
            .any(|t| t.url == "https://docs.rs/"));

        // 3. Unclean shutdown with ONLY home + pinned tabs -> returns None!
        let mut only_home_and_pin = BrowserSession::new_default(100);
        let pin = only_home_and_pin.open_tab("https://mail.example/", 150);
        assert!(only_home_and_pin.toggle_pin(pin));
        only_home_and_pin.save_with_clean_flag(&path, false).unwrap();
        assert!(BrowserSession::peek_unclean_recovery(&path).is_none());

        // 4. Legacy session.json without clean_shutdown defaults to true -> returns None.
        let raw_bytes = s.serialize_with_clean_flag(true).unwrap();
        let raw_str = String::from_utf8(raw_bytes).unwrap();
        assert!(raw_str.contains("\"clean_shutdown\": true"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pin_prunes_ghost_group_set_tab_group_keeps_contiguous_and_download_exempt_from_duplicates() {
        // 1. Pinning the sole member of a tab group clears group_id and prunes the empty group.
        let mut s = BrowserSession::new_default(100);
        let t1 = s.focused_tab_id();
        let t2 = s.open_tab("https://a.example/", 200);
        let t3 = s.open_tab("https://b.example/", 300);
        let t4 = s.open_tab("https://c.example/", 400);

        let solo_gid = s
            .create_tab_group(t2, "Solo".to_string(), TabGroupColor::Rose)
            .expect("solo group");
        assert_eq!(s.active_workspace_groups().len(), 1);
        assert!(s.toggle_pin(t2));
        assert!(s.tab(t2).unwrap().pinned);
        assert_eq!(s.tab(t2).unwrap().group_id, None);
        assert!(
            s.group_by_id(solo_gid).is_none(),
            "empty ghost group must be pruned when sole member is pinned"
        );
        // Pinned tab cannot be added to a group.
        let g2 = s
            .create_tab_group(t1, "Work".to_string(), TabGroupColor::Blue)
            .expect("work group");
        assert!(!s.set_tab_group(t2, Some(g2)));

        // 2. Adding a non-adjacent tab (t4) to group containing t1 moves t4 right next to t1!
        assert!(s.set_tab_group(t4, Some(g2)));
        let tab_ids: Vec<TabId> = s.active_workspace().tabs.iter().map(|t| t.id).collect();
        let pos_t1 = tab_ids.iter().position(|&id| id == t1).unwrap();
        let pos_t4 = tab_ids.iter().position(|&id| id == t4).unwrap();
        assert_eq!(
            pos_t1.abs_diff(pos_t4),
            1,
            "group members {t1} and {t4} must stay contiguous in ws.tabs: {tab_ids:?}"
        );
        assert!(s.tab(t3).is_some());

        // 3. find_duplicate_tab_ids excludes tabs with active_download == true.
        let mut s_dl = BrowserSession::new_default(100);
        let d1 = s_dl.open_tab("https://dl.example/file", 200);
        let d2 = s_dl.open_tab("https://dl.example/file", 300);
        let d3 = s_dl.open_tab("https://dl.example/file", 400);
        s_dl.tab_mut(d2).unwrap().active_download = true;
        assert!(s_dl.activate_tab(d3, 500));
        let dupes = s_dl.find_duplicate_tab_ids();
        assert_eq!(dupes, vec![d1]);
        assert!(!dupes.contains(&d2));
    }

    #[test]
    fn close_tab_ex_without_record_does_not_pollute_closed_tabs() {
        let mut s = BrowserSession::new_default(100);
        let t2 = s.open_tab("https://example.com/detach-me", 200);
        let t3 = s.open_tab("https://example.com/close-me", 300);

        // Detach/merge close passes record_closed = false -> closed_tabs stays empty.
        assert!(s.close_tab_ex(t2, 310, false).is_some());
        assert!(
            s.closed_tabs().is_empty(),
            "detach/merge close must NOT pollute closed_tabs"
        );
        assert!(!s.can_reopen_closed_tab());

        // Normal user close passes record_closed = true -> recorded in closed_tabs.
        assert!(s.close_tab(t3, 320).is_some());
        assert_eq!(s.closed_tabs().len(), 1);
        assert_eq!(s.closed_tabs()[0].url, "https://example.com/close-me");
    }

    #[test]
    fn meaningful_open_tab_count_ignores_inactive_workspace_placeholders() {
        let mut s = BrowserSession::new_default(100);
        // Default session has 3 workspaces (Genel, Video / Flow, Oyun), total_tab_count == 3,
        // but only 1 meaningful open tab (single-tab window must NOT detach into a copy!).
        assert_eq!(s.total_tab_count(), 3);
        assert_eq!(s.meaningful_open_tab_count(), 1);

        // Navigating the active tab alone still keeps meaningful_open_tab_count == 1.
        let t1 = s.focused_tab_id();
        s.record_navigation(t1, "https://example.com/only-tab", "Only Tab");
        assert_eq!(s.meaningful_open_tab_count(), 1);

        // Opening a 2nd tab in active workspace raises meaningful_open_tab_count to 2 -> detachable!
        let _t2 = s.open_tab("https://example.com/second", 200);
        assert_eq!(s.meaningful_open_tab_count(), 2);
    }

    #[test]
    fn transferred_tab_insert_and_startup_apply_preserve_full_state() {
        use crate::single_instance::TransferredTabPayload;

        let payload = TransferredTabPayload {
            url: "https://example.com/docs/v2".to_string(),
            title: "Anvil Docs v2".to_string(),
            pinned: true,
            muted: true,
            zoom_factor: 1.35,
            scroll_y: 612.25,
            history_entries: vec![
                "https://example.com/".to_string(),
                "https://example.com/docs/v1".to_string(),
                "https://example.com/docs/v2".to_string(),
            ],
            history_index: 2,
            screen_x: 300,
            screen_y: 40,
        };

        // 1. Merge into an existing window (`insert_transferred_tab`) preserves all fields and
        //    respects pinned boundary.
        let mut target = BrowserSession::new_default(100);
        let _u1 = target.open_tab("https://unpinned.example/", 150);
        let merged_id = target.insert_transferred_tab(&payload, Some(99), 200);
        assert_eq!(target.focused_tab_id(), merged_id);
        let merged = target.tab(merged_id).expect("merged tab exists");
        assert_eq!(merged.url, "https://example.com/docs/v2");
        assert_eq!(merged.title, "Anvil Docs v2");
        assert!(merged.pinned);
        assert!(merged.muted);
        assert!((merged.zoom_factor - 1.35).abs() < f64::EPSILON);
        assert!((merged.scroll_y - 612.25).abs() < f64::EPSILON);
        assert_eq!(merged.history.entries, payload.history_entries);
        assert_eq!(merged.history.index, 2);
        assert!(merged.history.can_go_back());
        // Pinned tab must be placed before unpinned tabs even if insert_index was 99.
        assert_eq!(target.active_workspace().tabs[0].id, merged_id);

        // 2. Startup handoff (`apply_transferred_tab_to`) preserves full state with no phantom
        //    `anvil://home` Back entry.
        let mut detached = BrowserSession::new_default(500);
        let first_id = detached.focused_tab_id();
        assert!(detached.apply_transferred_tab_to(first_id, &payload));
        let applied = detached.tab(first_id).expect("first tab exists");
        assert_eq!(applied.url, "https://example.com/docs/v2");
        assert_eq!(applied.title, "Anvil Docs v2");
        assert!(applied.pinned);
        assert!(applied.muted);
        assert!((applied.zoom_factor - 1.35).abs() < f64::EPSILON);
        assert!((applied.scroll_y - 612.25).abs() < f64::EPSILON);
        assert_eq!(applied.history.entries, payload.history_entries);
        assert_eq!(applied.history.index, 2);
        assert!(
            !applied.history.entries.iter().any(|u| u == DEFAULT_NEW_TAB_URL),
            "detached startup tab must have no phantom anvil://home Back entry"
        );
    }
}
