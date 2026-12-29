use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::config::Settings;
use crate::session::{BrowserSession, TabId, TabLifecycleState, TabState};
use crate::url_input::extract_domain;

/// Coordinates automatic, workspace-grace, and manual tab sleeping decisions
/// without mutating [`BrowserSession`] directly.
#[derive(Debug, Default)]
pub struct SleepCoordinator {
    grace_deadlines: BTreeMap<TabId, u64>,
}

impl SleepCoordinator {
    /// Creates an empty [`SleepCoordinator`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Schedules a grace deadline (`now_ms + grace_secs * 1000`) for each tab ID.
    pub fn schedule_workspace_grace(
        &mut self,
        tab_ids: impl IntoIterator<Item = TabId>,
        now_ms: u64,
        grace_secs: u32,
    ) {
        let due_at = now_ms.saturating_add(u64::from(grace_secs).saturating_mul(1000));
        for tab_id in tab_ids {
            self.grace_deadlines.insert(tab_id, due_at);
        }
    }

    /// Cancels any pending workspace grace timer for `tab_id`.
    pub fn cancel_grace(&mut self, tab_id: TabId) {
        self.grace_deadlines.remove(&tab_id);
    }

    /// Returns the number of tabs currently tracked with a pending workspace grace timer.
    pub fn pending_grace_count(&self) -> usize {
        self.grace_deadlines.len()
    }

    /// Returns `true` if `domain` matches any entry in `allowlist` either exactly or as a
    /// `.`-delimited subdomain (case-insensitive, ignoring empty/dot-only entries).
    pub fn domain_matches_allowlist(domain: &str, allowlist: &BTreeSet<String>) -> bool {
        let normalized = normalize_domain_pattern(domain);
        if normalized.is_empty() {
            return false;
        }
        allowlist.iter().any(|entry| {
            let pattern = normalize_domain_pattern(entry);
            !pattern.is_empty()
                && (normalized == pattern
                    || normalized
                        .strip_suffix(&pattern)
                        .is_some_and(|prefix| prefix.ends_with('.')))
        })
    }

    /// Returns `true` when `tab` is protected from automatic sleeping by any active rule.
    pub fn is_tab_protected(tab: &TabState, visible_tabs: &[TabId], settings: &Settings) -> bool {
        visible_tabs.contains(&tab.id)
            || tab.playing_audio
            || tab.pinned
            || tab.active_download
            || extract_domain(&tab.url)
                .is_some_and(|domain| Self::domain_matches_allowlist(&domain, &settings.never_sleep_domains))
    }

    /// Evaluates expired workspace grace timers and idle timeouts at `now_ms`, returning
    /// deduplicated `BackgroundLive` tab IDs eligible to sleep right now.
    pub fn evaluate_due_sleeps(
        &mut self,
        session: &BrowserSession,
        settings: &Settings,
        now_ms: u64,
    ) -> Vec<TabId> {
        let visible = session.visible_tab_ids();
        let auto_sleep_ms = (settings.auto_sleep_minutes > 0)
            .then(|| u64::from(settings.auto_sleep_minutes).saturating_mul(60_000));

        let mut expired_grace = BTreeSet::new();
        self.grace_deadlines.retain(|&tab_id, &mut due_at| {
            let Some(tab) = session.tab(tab_id) else {
                return false;
            };
            if tab.lifecycle != TabLifecycleState::BackgroundLive || visible.contains(&tab_id) {
                return false;
            }
            if now_ms >= due_at {
                expired_grace.insert(tab_id);
                return false;
            }
            true
        });

        self.collect_eligible_background_tabs(session, settings, &visible, |tab| {
            expired_grace.contains(&tab.id)
                || auto_sleep_ms.is_some_and(|limit_ms| {
                    now_ms.saturating_sub(tab.last_active_epoch_ms) >= limit_ms
                })
        })
    }

    /// Returns all unprotected `BackgroundLive` tabs across every workspace and clears
    /// their pending grace timers.
    pub fn sleep_all_inactive_now(
        &mut self,
        session: &BrowserSession,
        settings: &Settings,
    ) -> Vec<TabId> {
        let visible = session.visible_tab_ids();
        self.collect_eligible_background_tabs(session, settings, &visible, |_| true)
    }

    /// Validates a manual user request ("Şimdi Uyut") to sleep `tab_id`, refusing visible,
    /// already-sleeping, active, or nonexistent tabs and cancelling its grace timer if allowed.
    pub fn sleep_tab_now(&mut self, session: &BrowserSession, tab_id: TabId) -> bool {
        let Some(tab) = session.tab(tab_id) else {
            return false;
        };
        if tab.lifecycle != TabLifecycleState::BackgroundLive
            || session.visible_tab_ids().contains(&tab_id)
        {
            return false;
        }
        self.grace_deadlines.remove(&tab_id);
        true
    }

    fn collect_eligible_background_tabs(
        &mut self,
        session: &BrowserSession,
        settings: &Settings,
        visible: &[TabId],
        mut should_sleep: impl FnMut(&TabState) -> bool,
    ) -> Vec<TabId> {
        let mut due = Vec::new();
        let mut seen = HashSet::new();

        for ws in session.workspaces() {
            for tab in &ws.tabs {
                if tab.lifecycle != TabLifecycleState::BackgroundLive || !seen.insert(tab.id) {
                    continue;
                }
                if should_sleep(tab) && !Self::is_tab_protected(tab, visible, settings) {
                    self.grace_deadlines.remove(&tab.id);
                    due.push(tab.id);
                }
            }
        }

        due
    }
}

fn normalize_domain_pattern(raw: &str) -> String {
    raw.trim_matches(|c: char| c.is_whitespace() || c == '.')
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings_with_minutes(minutes: u32) -> Settings {
        Settings {
            auto_sleep_minutes: minutes,
            ..Settings::default()
        }
    }

    #[test]
    fn domain_allowlist_matching_handles_subdomains_case_dots_and_rejects_suffix_spoofs() {
        let mut allowlist = BTreeSet::new();
        allowlist.insert("  .Labs.Google.  ".to_string());
        allowlist.insert("   ".to_string());
        allowlist.insert("...".to_string());
        allowlist.insert(". . .".to_string());
        allowlist.insert("spotify.com".to_string());

        assert!(SleepCoordinator::domain_matches_allowlist(
            "labs.google",
            &allowlist
        ));
        assert!(SleepCoordinator::domain_matches_allowlist(
            "FX.LABS.GOOGLE",
            &allowlist
        ));
        assert!(SleepCoordinator::domain_matches_allowlist(
            "a.b.labs.google",
            &allowlist
        ));
        assert!(SleepCoordinator::domain_matches_allowlist(
            "open.spotify.com",
            &allowlist
        ));

        assert!(!SleepCoordinator::domain_matches_allowlist(
            "evil-labs.google",
            &allowlist
        ));
        assert!(!SleepCoordinator::domain_matches_allowlist(
            "notlabs.google",
            &allowlist
        ));
        assert!(!SleepCoordinator::domain_matches_allowlist(
            "labs.google.evil.com",
            &allowlist
        ));
        assert!(!SleepCoordinator::domain_matches_allowlist(
            "news.ycombinator.com",
            &allowlist
        ));
        assert!(!SleepCoordinator::domain_matches_allowlist("", &allowlist));
    }

    #[test]
    fn protection_rules_cover_split_view_audio_pinned_download_and_domains() {
        let mut session = BrowserSession::new_default(1_000);
        let left_id = session.active_workspace().active_tab;
        session.record_navigation(left_id, "https://news.ycombinator.com", "HN");

        let right_id = session.open_tab("https://example.org", 1_100);
        let bg_audio = session.open_tab("https://music.example.com", 1_200);
        let bg_pinned = session.open_tab("https://docs.example.com", 1_300);
        let bg_download = session.open_tab("https://files.example.com", 1_400);
        let bg_flow = session.open_tab("https://labs.google/fx/tools/flow", 1_500);
        let bg_flow_sub = session.open_tab("https://fx.labs.google/app", 1_600);
        let bg_spoof = session.open_tab("https://evil-labs.google/phish", 1_700);
        let bg_plain = session.open_tab("https://news.ycombinator.com/newest", 1_800);

        assert!(session.activate_tab(left_id, 1_900));
        assert!(session.open_tab_in_split(right_id, 2_000));

        session.tab_mut(bg_audio).unwrap().playing_audio = true;
        session.tab_mut(bg_pinned).unwrap().pinned = true;
        session.tab_mut(bg_download).unwrap().active_download = true;

        let visible = session.visible_tab_ids();
        assert_eq!(visible, vec![left_id, right_id]);
        let settings = Settings::default();

        assert!(SleepCoordinator::is_tab_protected(
            session.tab(left_id).unwrap(),
            &visible,
            &settings
        ));
        assert!(SleepCoordinator::is_tab_protected(
            session.tab(right_id).unwrap(),
            &visible,
            &settings
        ));
        assert!(SleepCoordinator::is_tab_protected(
            session.tab(bg_audio).unwrap(),
            &visible,
            &settings
        ));
        assert!(SleepCoordinator::is_tab_protected(
            session.tab(bg_pinned).unwrap(),
            &visible,
            &settings
        ));
        assert!(SleepCoordinator::is_tab_protected(
            session.tab(bg_download).unwrap(),
            &visible,
            &settings
        ));
        assert!(SleepCoordinator::is_tab_protected(
            session.tab(bg_flow).unwrap(),
            &visible,
            &settings
        ));
        assert!(SleepCoordinator::is_tab_protected(
            session.tab(bg_flow_sub).unwrap(),
            &visible,
            &settings
        ));

        assert!(!SleepCoordinator::is_tab_protected(
            session.tab(bg_spoof).unwrap(),
            &visible,
            &settings
        ));
        assert!(!SleepCoordinator::is_tab_protected(
            session.tab(bg_plain).unwrap(),
            &visible,
            &settings
        ));
    }

    #[test]
    fn workspace_grace_reevaluates_protections_on_expiry_and_prunes_cleanly() {
        let mut session = BrowserSession::new_default(1_000);
        let ws1_id = session.active_workspace_id();
        let ws2_id = session.workspaces()[1].id;

        let tab_audio_later = session.active_workspace().active_tab;
        session.record_navigation(tab_audio_later, "https://example.com/1", "1");

        let tab_flow_later = session.open_tab("https://example.com/2", 1_100);
        let tab_pinned_later = session.open_tab("https://example.com/3", 1_200);
        let tab_download_later = session.open_tab("https://example.com/4", 1_250);
        let tab_normal = session.open_tab("https://example.com/5", 1_300);
        let tab_to_close = session.open_tab("https://example.com/6", 1_400);

        let switch_at = 10_000;
        let candidates = session.switch_workspace(ws2_id, switch_at);
        assert_eq!(candidates.len(), 6);

        let settings = Settings::default();
        assert_eq!(settings.workspace_grace_seconds, 45);

        let mut coord = SleepCoordinator::new();
        coord.schedule_workspace_grace(
            candidates
                .iter()
                .copied()
                .chain(std::iter::once(tab_normal)),
            switch_at,
            settings.workspace_grace_seconds,
        );
        assert_eq!(coord.pending_grace_count(), 6);

        // At 40s (50_000 ms), none are due yet.
        assert!(coord
            .evaluate_due_sleeps(&session, &settings, 50_000)
            .is_empty());
        assert_eq!(coord.pending_grace_count(), 6);

        // At 42s (52_000 ms), protections change mid-grace and one tab closes.
        session.tab_mut(tab_audio_later).unwrap().playing_audio = true;
        session.record_navigation(tab_flow_later, "https://labs.google/fx/tools/flow", "Flow");
        session.tab_mut(tab_pinned_later).unwrap().pinned = true;
        session.tab_mut(tab_download_later).unwrap().active_download = true;
        assert!(session.close_tab(tab_to_close, 52_000).is_some());

        // At 46s (56_000 ms), only tab_normal sleeps; protected tabs are vetoed,
        // closed tab is pruned, and the grace map is empty afterward.
        let due = coord.evaluate_due_sleeps(&session, &settings, 56_000);
        assert_eq!(due, vec![tab_normal]);
        assert_eq!(coord.pending_grace_count(), 0);

        // Switching back to ws1 wakes its visible tab; returning later and sleeping ws2 works cleanly.
        let ws2_candidates = session.switch_workspace(ws1_id, 60_000);
        coord.schedule_workspace_grace(ws2_candidates, 60_000, 45);
        assert_eq!(coord.pending_grace_count(), 1);
        let ws2_tab = session.workspaces()[1].active_tab;
        assert_eq!(
            coord.evaluate_due_sleeps(&session, &settings, 105_000),
            vec![ws2_tab]
        );
        assert_eq!(coord.pending_grace_count(), 0);

        // Scheduling grace then returning to the workspace before expiry prunes its newly active/visible tab.
        let ws1_active_tab = session.active_workspace().active_tab;
        let back_candidates = session.switch_workspace(ws2_id, 110_000);
        coord.schedule_workspace_grace(back_candidates.clone(), 110_000, 45);
        assert_eq!(coord.pending_grace_count(), back_candidates.len());
        let _ = session.switch_workspace(ws1_id, 115_000);
        assert!(coord
            .evaluate_due_sleeps(&session, &settings, 120_000)
            .is_empty());
        // The newly active/visible tab in ws1 was pruned from grace_deadlines.
        assert_eq!(coord.pending_grace_count(), back_candidates.len() - 1);
        for id in back_candidates {
            if id != ws1_active_tab {
                coord.cancel_grace(id);
            }
        }
        assert_eq!(coord.pending_grace_count(), 0);
    }

    #[test]
    fn idle_timeout_zero_disables_auto_sleep_and_clock_regression_is_safe() {
        let mut session = BrowserSession::new_default(100_000);
        let bg_tab = session.active_workspace().active_tab;
        session.record_navigation(bg_tab, "https://example.org", "Example");
        let active_tab = session.open_tab("https://example.com", 100_000);
        assert_eq!(
            session.tab(bg_tab).unwrap().lifecycle,
            TabLifecycleState::BackgroundLive
        );
        assert_eq!(
            session.tab(active_tab).unwrap().lifecycle,
            TabLifecycleState::Active
        );

        let mut coord = SleepCoordinator::new();

        // auto_sleep_minutes == 0 never auto-sleeps on idle.
        let disabled = settings_with_minutes(0);
        assert!(coord
            .evaluate_due_sleeps(&session, &disabled, 999_999_999)
            .is_empty());

        // Clock regression (now_ms < last_active_epoch_ms) must not underflow or sleep.
        let ten_min = settings_with_minutes(10);
        assert!(coord
            .evaluate_due_sleeps(&session, &ten_min, 50_000)
            .is_empty());

        // Just before 10 min (599_999 ms elapsed): not due.
        assert!(coord
            .evaluate_due_sleeps(&session, &ten_min, 699_999)
            .is_empty());

        // Exactly at 10 min (600_000 ms elapsed): bg_tab is due; active_tab is never returned.
        assert_eq!(
            coord.evaluate_due_sleeps(&session, &ten_min, 700_000),
            vec![bg_tab]
        );

        // Once transitioned to Sleeping, it is never returned again.
        session.tab_mut(bg_tab).unwrap().lifecycle = TabLifecycleState::Sleeping;
        assert!(coord
            .evaluate_due_sleeps(&session, &ten_min, 800_000)
            .is_empty());
    }

    #[test]
    fn saturating_arithmetic_prevents_overflow_on_extreme_durations() {
        let mut session = BrowserSession::new_default(1_000);
        let ws2_id = session.workspaces()[1].id;
        let candidates = session.switch_workspace(ws2_id, 2_000);
        let bg_tab = candidates[0];

        let mut coord = SleepCoordinator::new();
        coord.schedule_workspace_grace([bg_tab], u64::MAX - 5, u32::MAX);
        assert_eq!(coord.pending_grace_count(), 1);

        let disabled_idle = settings_with_minutes(0);
        assert!(coord
            .evaluate_due_sleeps(&session, &disabled_idle, u64::MAX - 1)
            .is_empty());
        assert_eq!(
            coord.evaluate_due_sleeps(&session, &disabled_idle, u64::MAX),
            vec![bg_tab]
        );
        assert_eq!(coord.pending_grace_count(), 0);

        let max_minutes = settings_with_minutes(u32::MAX);
        let max_idle_ms = u64::from(u32::MAX) * 60_000;
        assert!(coord
            .evaluate_due_sleeps(&session, &max_minutes, 2_000 + max_idle_ms - 1)
            .is_empty());
        assert_eq!(
            coord.evaluate_due_sleeps(&session, &max_minutes, 2_000 + max_idle_ms),
            vec![bg_tab]
        );
    }

    #[test]
    fn sleep_all_inactive_now_respects_protections_and_states_across_workspaces() {
        let mut session = BrowserSession::new_default(1_000);
        let ws1_bg_unprotected = session.active_workspace().active_tab;
        session.record_navigation(ws1_bg_unprotected, "https://example.org", "Org");
        let ws1_bg_pinned = session.open_tab("https://example.net", 1_100);
        session.tab_mut(ws1_bg_pinned).unwrap().pinned = true;
        let ws1_active = session.open_tab("https://example.com", 1_200);

        let ws2_id = session.workspaces()[1].id;
        let _ = session.switch_workspace(ws2_id, 2_000);
        let ws2_sleeping_to_active = session.active_workspace().active_tab;
        let ws2_bg_flow = session.open_tab("https://labs.google/fx/tools/flow", 2_100);
        let ws2_bg_unprotected = session.open_tab("https://rust-lang.org", 2_200);
        let ws2_active = session.open_tab("https://docs.rs", 2_300);

        // Put ws1_active into Sleeping to verify already-Sleeping tabs are skipped.
        session.tab_mut(ws1_active).unwrap().lifecycle = TabLifecycleState::Sleeping;
        assert_eq!(
            session.tab(ws2_sleeping_to_active).unwrap().lifecycle,
            TabLifecycleState::BackgroundLive
        );
        assert_eq!(
            session.tab(ws2_active).unwrap().lifecycle,
            TabLifecycleState::Active
        );
        assert_eq!(
            session.tab(ws2_bg_flow).unwrap().lifecycle,
            TabLifecycleState::BackgroundLive
        );

        let mut coord = SleepCoordinator::new();
        coord.schedule_workspace_grace(
            [ws1_bg_unprotected, ws1_bg_pinned, ws2_bg_unprotected],
            2_500,
            45,
        );

        let settings = settings_with_minutes(0);
        let slept = coord.sleep_all_inactive_now(&session, &settings);
        assert_eq!(
            slept,
            vec![ws1_bg_unprotected, ws2_sleeping_to_active, ws2_bg_unprotected]
        );
        // Pinned tab kept its grace timer (not slept), while slept tabs cleared theirs.
        assert_eq!(coord.pending_grace_count(), 1);
    }

    #[test]
    fn sleep_tab_now_allows_manual_sleep_on_protected_background_but_refuses_visible_or_sleeping() {
        let mut session = BrowserSession::new_default(1_000);
        let bg_pinned_flow = session.active_workspace().active_tab;
        session.record_navigation(bg_pinned_flow, "https://labs.google/fx/tools/flow", "Flow");
        session.tab_mut(bg_pinned_flow).unwrap().pinned = true;

        let visible_left = session.open_tab("https://example.com", 1_100);
        let visible_right = session.open_tab("https://example.org", 1_200);
        assert!(session.activate_tab(visible_left, 1_300));
        assert!(session.open_tab_in_split(visible_right, 1_400));

        let mut coord = SleepCoordinator::new();
        coord.schedule_workspace_grace([bg_pinned_flow, visible_right], 1_500, 45);

        // Visible tabs (either pane in split view) and nonexistent tabs are refused.
        assert!(!coord.sleep_tab_now(&session, visible_left));
        assert!(!coord.sleep_tab_now(&session, visible_right));
        assert!(!coord.sleep_tab_now(&session, 999_999));

        // Background tab (even pinned + labs.google) succeeds for explicit manual sleep and cancels grace.
        assert!(coord.sleep_tab_now(&session, bg_pinned_flow));
        session.tab_mut(bg_pinned_flow).unwrap().lifecycle = TabLifecycleState::Sleeping;
        assert_eq!(coord.pending_grace_count(), 1);

        // Already-sleeping tab is refused.
        assert!(!coord.sleep_tab_now(&session, bg_pinned_flow));
    }
}
