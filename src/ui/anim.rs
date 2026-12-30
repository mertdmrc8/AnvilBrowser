use crate::ui::layout::{RAIL_COLLAPSED_WIDTH_LOGICAL, RAIL_EXPANDED_WIDTH_LOGICAL};

const EPSILON: f32 = 0.001;

/// Smooth decelerating cubic easing (`0.0..=1.0` -> `0.0..=1.0`).
#[inline]
pub fn ease_out_cubic(t: f32) -> f32 {
    if !t.is_finite() {
        return 1.0;
    }
    let c = t.clamp(0.0, 1.0);
    1.0 - (1.0 - c).powi(3)
}

/// Zero-allocation single-channel tween driven by an on-demand timer.
///
/// Immediately clears `active` upon reaching `target` so the host can kill its
/// animation timer and achieve 0% idle CPU.
#[derive(Debug, Clone)]
pub struct TweenFloat {
    start: f32,
    current: f32,
    target: f32,
    elapsed: f32,
    duration: f32,
    active: bool,
}

impl TweenFloat {
    /// Creates an already-settled tween positioned at `value`.
    pub fn new_settled(value: f32) -> Self {
        let v = if value.is_finite() { value } else { 0.0 };
        Self {
            start: v,
            current: v,
            target: v,
            elapsed: 0.0,
            duration: 0.0,
            active: false,
        }
    }

    /// Starts (or smoothly retargets mid-flight) toward `target` over `duration_secs`.
    /// No-op when `target` matches the current target within `0.001`.
    pub fn set_target(&mut self, target: f32, duration_secs: f32) {
        if !target.is_finite() {
            return;
        }
        if (target - self.target).abs() < EPSILON {
            return;
        }
        if !duration_secs.is_finite() || duration_secs <= EPSILON {
            self.snap(target);
            return;
        }
        self.start = self.current;
        self.target = target;
        self.elapsed = 0.0;
        self.duration = duration_secs;
        self.active = true;
    }

    /// Immediately jumps to `value` and stops animation.
    pub fn snap(&mut self, value: f32) {
        let v = if value.is_finite() { value } else { 0.0 };
        self.start = v;
        self.current = v;
        self.target = v;
        self.elapsed = 0.0;
        self.duration = 0.0;
        self.active = false;
    }

    /// Advances the tween by `dt_secs` seconds. Returns `true` if `current` changed
    /// or the tween finished settling on this step.
    pub fn step(&mut self, dt_secs: f32) -> bool {
        if !self.active {
            return false;
        }
        let dt = if dt_secs.is_finite() {
            dt_secs.max(0.0)
        } else {
            0.0
        };
        let prev = self.current;
        self.elapsed += dt;
        if self.elapsed >= self.duration || self.duration <= 0.0 {
            self.current = self.target;
            self.active = false;
            return true;
        }
        let progress = (self.elapsed / self.duration).clamp(0.0, 1.0);
        let eased = ease_out_cubic(progress);
        self.current = self.start + (self.target - self.start) * eased;
        (self.current - prev).abs() > 0.0001
    }

    #[inline]
    pub fn value(&self) -> f32 {
        self.current
    }

    #[inline]
    pub fn target(&self) -> f32 {
        self.target
    }

    #[inline]
    pub fn is_active(&self) -> bool {
        self.active
    }
}

/// Immutable per-frame visual motion snapshot passed into [`crate::ui::renderer::ChromeRenderer`].
///
/// `Default` represents a static/settled state so offscreen renders and unit tests
/// behave identically without configuring motion channels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChromeMotionSnapshot {
    pub hover_alpha: f32,
    pub url_focus_alpha: f32,
    pub active_tab_indicator_pos: Option<f32>,
    pub sidebar_label_alpha: f32,
    pub tab_switch_pulse: f32,
}

impl Default for ChromeMotionSnapshot {
    fn default() -> Self {
        Self {
            hover_alpha: 1.0,
            url_focus_alpha: 0.0,
            active_tab_indicator_pos: None,
            sidebar_label_alpha: 1.0,
            tab_switch_pulse: 0.0,
        }
    }
}

/// Result returned by [`ChromeMotionState::step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MotionStepResult {
    pub changed: bool,
    pub layout_changed: bool,
    pub scroll_changed: bool,
    pub sidebar_changed: bool,
    pub tab_changed: bool,
    pub url_changed: bool,
    pub hover_changed: bool,
    pub pulse_changed: bool,
}

/// Tracks all chrome motion channels for 60fps transitions with zero idle CPU.
#[derive(Debug, Clone)]
pub struct ChromeMotionState {
    pub sidebar_progress: TweenFloat,
    pub active_tab_pos: TweenFloat,
    pub url_focus_alpha: TweenFloat,
    pub hover_alpha: TweenFloat,
    pub tab_scroll: TweenFloat,
    pub tab_switch_pulse: TweenFloat,
    speed_scale: f32,
    active_tab_pos_initialized: bool,
}

impl ChromeMotionState {
    pub const SIDEBAR_DURATION_SECS: f32 = 0.20;
    pub const ACTIVE_TAB_DURATION_SECS: f32 = 0.16;
    pub const URL_FOCUS_DURATION_SECS: f32 = 0.14;
    pub const HOVER_DURATION_SECS: f32 = 0.10;
    pub const TAB_SCROLL_DURATION_SECS: f32 = 0.13;
    pub const TAB_SWITCH_PULSE_DURATION_SECS: f32 = 0.28;

    pub fn new(sidebar_expanded: bool) -> Self {
        Self {
            sidebar_progress: TweenFloat::new_settled(if sidebar_expanded { 1.0 } else { 0.0 }),
            active_tab_pos: TweenFloat::new_settled(0.0),
            url_focus_alpha: TweenFloat::new_settled(0.0),
            hover_alpha: TweenFloat::new_settled(1.0),
            tab_scroll: TweenFloat::new_settled(0.0),
            tab_switch_pulse: TweenFloat::new_settled(0.0),
            speed_scale: 1.0,
            active_tab_pos_initialized: false,
        }
    }

    #[inline]
    pub fn speed_scale(&self) -> f32 {
        self.speed_scale
    }

    /// Sets duration multiplier (`0.0` disables motion and immediately snaps all channels).
    pub fn set_speed_scale(&mut self, scale: f32) {
        let clamped = if scale.is_finite() {
            scale.max(0.0)
        } else {
            1.0
        };
        self.speed_scale = clamped;
        if clamped <= 0.01 {
            self.snap_all();
        }
    }

    /// Fires a brief accent/ink arrival pulse on the newly focused tab.
    pub fn trigger_tab_switch_pulse(&mut self) {
        if self.speed_scale <= 0.01 {
            self.tab_switch_pulse.snap(0.0);
            return;
        }
        self.tab_switch_pulse.snap(1.0);
        self.tab_switch_pulse
            .set_target(0.0, Self::TAB_SWITCH_PULSE_DURATION_SECS);
    }

    pub fn is_animating(&self) -> bool {
        self.sidebar_progress.is_active()
            || self.active_tab_pos.is_active()
            || self.url_focus_alpha.is_active()
            || self.hover_alpha.is_active()
            || self.tab_scroll.is_active()
            || self.tab_switch_pulse.is_active()
    }

    /// Immediately settles all motion channels to their targets so chrome uses 0% CPU.
    pub fn snap_all(&mut self) {
        self.sidebar_progress.snap(self.sidebar_progress.target());
        self.active_tab_pos.snap(self.active_tab_pos.target());
        self.url_focus_alpha.snap(self.url_focus_alpha.target());
        self.hover_alpha.snap(self.hover_alpha.target());
        self.tab_scroll.snap(self.tab_scroll.target());
        self.tab_switch_pulse.snap(0.0);
    }

    pub fn step(&mut self, dt_secs: f32) -> MotionStepResult {
        if self.speed_scale <= 0.01 {
            let was_sidebar = self.sidebar_progress.is_active();
            let was_scroll = self.tab_scroll.is_active();
            let was_tab = self.active_tab_pos.is_active();
            let was_url = self.url_focus_alpha.is_active();
            let was_hover = self.hover_alpha.is_active();
            let was_pulse = self.tab_switch_pulse.is_active();
            let was_any = self.is_animating();
            self.snap_all();
            return MotionStepResult {
                changed: was_any,
                layout_changed: was_sidebar || was_scroll,
                scroll_changed: was_scroll,
                sidebar_changed: was_sidebar,
                tab_changed: was_tab,
                url_changed: was_url,
                hover_changed: was_hover,
                pulse_changed: was_pulse,
            };
        }
        let scaled_dt = if dt_secs.is_finite() {
            dt_secs.max(0.0) / self.speed_scale
        } else {
            0.0
        };
        let sidebar_changed = self.sidebar_progress.step(scaled_dt);
        let tab_changed = self.active_tab_pos.step(scaled_dt);
        let url_changed = self.url_focus_alpha.step(scaled_dt);
        let hover_changed = self.hover_alpha.step(scaled_dt);
        let scroll_changed = self.tab_scroll.step(scaled_dt);
        let pulse_changed = self.tab_switch_pulse.step(scaled_dt);
        let layout_changed = sidebar_changed || scroll_changed;
        MotionStepResult {
            changed: layout_changed || tab_changed || url_changed || hover_changed || pulse_changed,
            layout_changed,
            scroll_changed,
            sidebar_changed,
            tab_changed,
            url_changed,
            hover_changed,
            pulse_changed,
        }
    }

    /// Glides the active tab indicator to `pos`, snapping on first observation.
    pub fn set_active_tab_target(&mut self, pos: f32, duration_secs: f32) {
        if !pos.is_finite() {
            return;
        }
        if !self.active_tab_pos_initialized || self.speed_scale <= 0.01 {
            self.active_tab_pos.snap(pos);
            self.active_tab_pos_initialized = true;
        } else {
            self.active_tab_pos.set_target(pos, duration_secs);
        }
    }

    /// Immediately places the active tab indicator at `pos` (e.g., on workspace switch/resize).
    pub fn snap_active_tab_pos(&mut self, pos: f32) {
        if !pos.is_finite() {
            return;
        }
        self.active_tab_pos.snap(pos);
        self.active_tab_pos_initialized = true;
    }

    pub fn snapshot(&self, url_edit_active: bool) -> ChromeMotionSnapshot {
        let focus = if url_edit_active
            && !self.url_focus_alpha.is_active()
            && self.url_focus_alpha.value() <= EPSILON
        {
            1.0
        } else {
            self.url_focus_alpha.value().clamp(0.0, 1.0)
        };
        ChromeMotionSnapshot {
            hover_alpha: self.hover_alpha.value().clamp(0.0, 1.0),
            url_focus_alpha: focus,
            active_tab_indicator_pos: if self.active_tab_pos_initialized {
                Some(self.active_tab_pos.value())
            } else {
                None
            },
            sidebar_label_alpha: self.sidebar_progress.value().clamp(0.0, 1.0),
            tab_switch_pulse: self.tab_switch_pulse.value().clamp(0.0, 1.0),
        }
    }

    /// Interpolates the left rail logical width smoothly between collapsed (`48`)
    /// and expanded (`190`) matching [`crate::ui::layout`] so settlement never snaps.
    pub fn sidebar_width_logical(&self) -> i32 {
        let lo = RAIL_COLLAPSED_WIDTH_LOGICAL as f32;
        let hi = RAIL_EXPANDED_WIDTH_LOGICAL as f32;
        let p = self.sidebar_progress.value().clamp(0.0, 1.0);
        (lo + (hi - lo) * p).round() as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_cubic_bounds_and_monotonic_deceleration() {
        assert_eq!(ease_out_cubic(-1.0), 0.0);
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert!((ease_out_cubic(0.5) - 0.875).abs() < 1e-5);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert_eq!(ease_out_cubic(2.5), 1.0);
        assert_eq!(ease_out_cubic(f32::NAN), 1.0);

        let a = ease_out_cubic(0.25);
        let b = ease_out_cubic(0.50);
        let c = ease_out_cubic(0.75);
        assert!(a < b && b < c);
        // Decelerates: first quarter travels farther than last quarter.
        assert!(a > 1.0 - c);
    }

    #[test]
    fn tween_float_converges_retargets_mid_flight_and_settles_inactive() {
        let mut t = TweenFloat::new_settled(0.0);
        assert!(!t.is_active());
        assert!(!t.step(0.016));

        // Setting near-identical target is a no-op.
        t.set_target(0.0005, 0.2);
        assert!(!t.is_active());

        // Start 0 -> 1 over 0.20s.
        t.set_target(1.0, 0.20);
        assert!(t.is_active());
        assert!(t.step(0.05));
        let mid = t.value();
        assert!(mid > 0.0 && mid < 1.0);

        // Retarget mid-flight preserves current position as new start.
        t.set_target(0.0, 0.16);
        assert!(t.is_active());
        assert!((t.start - mid).abs() < 1e-5);

        // Repeat set_target with same target does not restart elapsed time.
        assert!(t.step(0.04));
        let after_step = t.value();
        t.set_target(0.0, 0.16);
        assert!((t.value() - after_step).abs() < 1e-5);
        assert!(t.elapsed >= 0.039);

        // Remaining duration snaps cleanly to exact target and becomes inactive.
        assert!(t.step(0.20));
        assert_eq!(t.value(), 0.0);
        assert!(!t.is_active());
        // Zero-CPU idle: subsequent steps return false.
        assert!(!t.step(0.016));

        // Zero duration snaps immediately.
        t.set_target(50.0, 0.0);
        assert_eq!(t.value(), 50.0);
        assert!(!t.is_active());
    }

    #[test]
    fn chrome_motion_state_settles_to_zero_cpu_and_interpolates_sidebar() {
        let mut m = ChromeMotionState::new(false);
        assert!(!m.is_animating());
        assert_eq!(m.sidebar_width_logical(), RAIL_COLLAPSED_WIDTH_LOGICAL);
        assert_eq!(m.snapshot(false).sidebar_label_alpha, 0.0);
        assert_eq!(m.snapshot(false).active_tab_indicator_pos, None);
        assert_eq!(m.snapshot(true).url_focus_alpha, 1.0);

        // Trigger sidebar expand + hover + url focus + tab glide + scroll.
        m.sidebar_progress
            .set_target(1.0, ChromeMotionState::SIDEBAR_DURATION_SECS);
        m.set_active_tab_target(100.0, ChromeMotionState::ACTIVE_TAB_DURATION_SECS);
        m.set_active_tab_target(168.0, ChromeMotionState::ACTIVE_TAB_DURATION_SECS);
        m.url_focus_alpha.snap(0.08);
        m.url_focus_alpha
            .set_target(1.0, ChromeMotionState::URL_FOCUS_DURATION_SECS);
        m.hover_alpha.snap(0.15);
        m.hover_alpha
            .set_target(1.0, ChromeMotionState::HOVER_DURATION_SECS);
        m.tab_scroll
            .set_target(68.0, ChromeMotionState::TAB_SCROLL_DURATION_SECS);
        assert!(m.is_animating());

        // snap_all immediately settles every channel to 0% idle CPU.
        let mut snapped = m.clone();
        snapped.snap_all();
        assert!(!snapped.is_animating());
        assert_eq!(snapped.sidebar_width_logical(), RAIL_EXPANDED_WIDTH_LOGICAL);
        assert_eq!(snapped.tab_scroll.value(), 68.0);
        assert_eq!(snapped.snapshot(true).active_tab_indicator_pos, Some(168.0));

        // Step once at 16ms: all channels progress smoothly.
        let s1 = m.step(0.016);
        assert!(s1.changed);
        assert!(s1.layout_changed);
        assert!(s1.scroll_changed);
        let mid_w = m.sidebar_width_logical();
        assert!(mid_w > RAIL_COLLAPSED_WIDTH_LOGICAL && mid_w < RAIL_EXPANDED_WIDTH_LOGICAL);
        let snap_mid = m.snapshot(true);
        assert!(snap_mid.url_focus_alpha > 0.08 && snap_mid.url_focus_alpha < 1.0);
        assert!(snap_mid.hover_alpha > 0.15 && snap_mid.hover_alpha < 1.0);
        let ind = snap_mid.active_tab_indicator_pos.expect("indicator initialized");
        assert!(ind > 100.0 && ind < 168.0);

        // Advance past longest duration (0.20s): every channel settles to inactive!
        for _ in 0..20 {
            m.step(0.016);
        }
        assert!(!m.is_animating());
        assert_eq!(m.sidebar_width_logical(), RAIL_EXPANDED_WIDTH_LOGICAL);
        let settled = m.snapshot(true);
        assert_eq!(settled.sidebar_label_alpha, 1.0);
        assert_eq!(settled.url_focus_alpha, 1.0);
        assert_eq!(settled.hover_alpha, 1.0);
        assert_eq!(settled.active_tab_indicator_pos, Some(168.0));

        // Idle step reports zero work.
        let idle = m.step(0.016);
        assert_eq!(idle, MotionStepResult::default());
    }

    #[test]
    fn speed_scale_snaps_when_zero_and_scales_step_progression_proportionally() {
        let mut fast = ChromeMotionState::new(false);
        fast.set_speed_scale(0.6);
        fast.sidebar_progress
            .set_target(1.0, ChromeMotionState::SIDEBAR_DURATION_SECS);
        fast.trigger_tab_switch_pulse();
        assert_eq!(fast.snapshot(false).tab_switch_pulse, 1.0);
        assert!(fast.step(0.06).changed);

        let mut slow = ChromeMotionState::new(false);
        slow.set_speed_scale(1.95);
        slow.sidebar_progress
            .set_target(1.0, ChromeMotionState::SIDEBAR_DURATION_SECS);
        slow.trigger_tab_switch_pulse();
        assert!(slow.step(0.06).changed);

        // Fast (0.6x duration) travels further and decays pulse faster than Cinematic (1.95x).
        assert!(fast.sidebar_progress.value() > slow.sidebar_progress.value());
        assert!(fast.tab_switch_pulse.value() < slow.tab_switch_pulse.value());

        // Speed 0.0 snaps every active channel immediately and suppresses pulse.
        slow.set_speed_scale(0.0);
        assert!(!slow.is_animating());
        assert_eq!(slow.sidebar_progress.value(), 1.0);
        assert_eq!(slow.tab_switch_pulse.value(), 0.0);
        slow.trigger_tab_switch_pulse();
        assert_eq!(slow.tab_switch_pulse.value(), 0.0);
        assert!(!slow.is_animating());
        slow.set_active_tab_target(120.0, ChromeMotionState::ACTIVE_TAB_DURATION_SECS);
        slow.set_active_tab_target(240.0, ChromeMotionState::ACTIVE_TAB_DURATION_SECS);
        assert_eq!(slow.snapshot(false).active_tab_indicator_pos, Some(240.0));
        assert!(!slow.is_animating());
    }
}
