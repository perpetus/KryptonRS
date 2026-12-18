//! Host-style horizontal tab icon slot and alert indicator controller
//! (ported from `chrome/browser/ui/views/tabs/tab/tab_icon.cc`,
//! `alert_indicator_button.cc`, `tab_alert_controller.cc`, and
//! `ui/gfx/paint_throbber.cc`).
//!
//! Uses only the flags currently sent over `KrTab`; host states absent from the
//! ABI (waiting vs loading split, network error, hardware/VR/PiP alerts,
//! blocked-dialog vs title-change attention split) are documented in the port
//! report.

use std::{collections::HashMap, sync::Arc, time::Instant};

use gpui::prelude::*;
use gpui::{
    AnyElement, Bounds, PathBuilder, Pixels, RenderImage, Rgba, canvas, div, img, point, px,
};
use kr_core::{
    core::{flags::Flags, ids::TabId},
    model::tabs::TabFlag,
};
use kr_i18n::t;
use kr_ui::{CubicBezier, Icon, IconButton, IconRole, IconSurface, IconView};

use crate::sidebar::tab_row::render_site_icon;

/// Host throbber constants (`ui/gfx/paint_throbber.cc:24-32`).
const MAX_ARC_DEGREES: f32 = 270.0;
const ARC_TIME_SECS: f32 = 2.0 / 3.0;
const ROTATION_TIME_SECS: f32 = 1.568;
const MIN_SWEEP_DEGREES: f32 = 5.0;
const THROBBER_STROKE_DP: f32 = 2.0;

/// Host `gfx::Tween::FAST_OUT_SLOW_IN` (`ui/gfx/animation/tween.cc:82-85`).
const FAST_OUT_SLOW_IN: CubicBezier = CubicBezier::new(0.4, 0.0, 0.2, 1.0);

/// Favicon inset while loading inside the spinning ring (`tab_icon.cc:398`).
const LOADING_FAVICON_INSET_DP: f32 = 1.0 + THROBBER_STROKE_DP;
/// Favicon scale animation duration (`tab_icon.cc:507-508`).
const FAVICON_SIZE_ANIM_SECS: f32 = 0.25;
/// Crashed icon transition duration (`tab_icon.cc:69`).
const CRASH_ANIM_SECS: f32 = 1.0;

/// Pinned-tab attention dot radius (`kAttentionIndicatorRadius`, `tab_icon.cc:52`).
const ATTENTION_DOT_RADIUS_DP: f32 = 3.0;
/// Halo width around the attention dot (`kIndicatorCropRadius = 4.5`,
/// `tab_icon.cc:302`).
const ATTENTION_HALO_BORDER_DP: f32 = 1.5;

/// Alert indicator fade durations (`alert_indicator_button.cc:43-47`).
const ALERT_FADE_IN_SECS: f32 = 0.2;
const ALERT_FADE_OUT_SECS: f32 = 1.0;
const ALERT_MIN_HOLD_SECS: f32 = 5.0;
/// Two fade-in/out pulses followed by a final fade-in (`alert_indicator_button.cc:60-80`).
const RECORDING_PULSE_TOTAL_SECS: f32 =
    2.0 * (ALERT_FADE_IN_SECS + ALERT_FADE_OUT_SECS) + ALERT_FADE_IN_SECS;

/// Minimum click-to-select width multiple required before click-to-mute is
/// enabled on inactive tabs (`kMinMouseSelectableAreaPercent = 250`,
/// `alert_indicator_button.cc:86, 282-283`).
const MUTE_TOGGLE_MIN_WIDTH_FACTOR: f32 = 2.5;

/// Host alert indicator states derivable from `KrTab` flags, ordered from
/// highest to lowest priority (`tab_alert_controller.cc:45-70`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TabAlert {
    /// Host priorities 17–18 (`kTabCapturing` / `kDesktopCapturing`).
    Capturing,
    /// Host priorities 14–16 (`kVideoRecording` / `kAudioRecording` / `kMediaRecording`).
    Recording,
    /// Host priority 1 (`kAudioMuting`).
    Muted,
    /// Host priority 0 (`kAudioPlaying`).
    Audible,
}

impl TabAlert {
    /// Selects the highest-priority alert represented in `flags`.
    #[must_use]
    pub(crate) fn from_flags(flags: Flags<TabFlag>) -> Option<Self> {
        if flags.has(TabFlag::Capturing) {
            Some(Self::Capturing)
        } else if flags.has(TabFlag::Recording) {
            Some(Self::Recording)
        } else if flags.has(TabFlag::Muted) {
            Some(Self::Muted)
        } else if flags.has(TabFlag::Audible) {
            Some(Self::Audible)
        } else {
            None
        }
    }

    #[must_use]
    pub(crate) const fn icon_role(self) -> IconRole {
        match self {
            Self::Capturing => IconRole::Screen,
            Self::Recording => IconRole::Camera,
            Self::Muted => IconRole::SpeakerOff,
            Self::Audible => IconRole::Speaker,
        }
    }

    #[must_use]
    pub(crate) const fn is_audio(self) -> bool {
        matches!(self, Self::Muted | Self::Audible)
    }

    #[must_use]
    pub(crate) const fn is_recording_or_capturing(self) -> bool {
        matches!(self, Self::Recording | Self::Capturing)
    }
}

/// Host `gfx::Tween::EASE_IN` (`ui/gfx/animation/tween.cc:36-37`).
#[inline]
fn ease_in_quad(t: f32) -> f32 {
    let c = t.clamp(0.0, 1.0);
    c * c
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AlertFadeKind {
    None,
    FadeIn,
    FadeOut(u32), // duration in ms so camera/mic minimum hold is exact
    RecordingPulse,
}

/// Per-tab icon and alert animation state retained across frames.
#[derive(Clone, Debug)]
pub(crate) struct TabIconState {
    loading: bool,
    loading_start: Option<Instant>,
    favicon_size: f32,
    favicon_anim_start: Option<Instant>,
    favicon_anim_from: f32,
    favicon_anim_to: f32,

    crashed: bool,
    show_crashed: bool,
    crash_start: Option<Instant>,
    hiding_fraction: f32,

    alert: Option<TabAlert>,
    showing_alert: Option<TabAlert>,
    alert_fade_start: Option<Instant>,
    alert_fade_kind: AlertFadeKind,
    alert_opacity: f32,
    recording_started_at: Option<Instant>,
}

impl TabIconState {
    fn initial(flags: Flags<TabFlag>, has_custom_favicon: bool, now: Instant) -> Self {
        let loading = flags.has(TabFlag::Loading);
        let crashed = flags.has(TabFlag::Crashed);
        let alert = TabAlert::from_flags(flags);
        Self {
            loading,
            loading_start: loading.then_some(now),
            favicon_size: if loading || !has_custom_favicon {
                0.0
            } else {
                1.0
            },
            favicon_anim_start: None,
            favicon_anim_from: 1.0,
            favicon_anim_to: 1.0,
            crashed,
            show_crashed: crashed,
            crash_start: None,
            hiding_fraction: 0.0,
            alert,
            showing_alert: alert,
            alert_fade_start: None,
            alert_fade_kind: AlertFadeKind::None,
            alert_opacity: if alert.is_some() { 1.0 } else { 0.0 },
            recording_started_at: alert
                .is_some_and(TabAlert::is_recording_or_capturing)
                .then_some(now),
        }
    }

    /// Whether an alert indicator is currently visible (including fading out).
    #[must_use]
    pub(crate) const fn has_showing_alert(&self) -> bool {
        self.showing_alert.is_some()
    }

    fn is_animating(&self) -> bool {
        self.loading
            || self.favicon_anim_start.is_some()
            || self.crash_start.is_some()
            || self.alert_fade_start.is_some()
    }

    /// Synchronizes state transitions from updated `KrTab` flags.
    fn sync(&mut self, flags: Flags<TabFlag>, has_custom_favicon: bool, now: Instant) {
        let loading = flags.has(TabFlag::Loading);
        if loading != self.loading {
            self.loading = loading;
            if loading {
                self.loading_start = Some(now);
                self.start_favicon_size_anim(0.0, now);
            } else {
                self.loading_start = None;
                let target = if has_custom_favicon { 1.0 } else { 0.0 };
                self.start_favicon_size_anim(target, now);
            }
        }

        let crashed = flags.has(TabFlag::Crashed);
        if crashed != self.crashed {
            self.crashed = crashed;
            if crashed {
                self.crash_start = Some(now);
            } else {
                self.crash_start = None;
                self.show_crashed = false;
                self.hiding_fraction = 0.0;
            }
        }

        let next_alert = TabAlert::from_flags(flags);
        if next_alert != self.alert {
            let prev = self.alert;
            self.alert = next_alert;
            // Instant swap between audible and muted (`alert_indicator_button.cc:239-245`).
            if matches!(
                (prev, next_alert),
                (Some(TabAlert::Audible), Some(TabAlert::Muted))
                    | (Some(TabAlert::Muted), Some(TabAlert::Audible))
            ) {
                self.showing_alert = next_alert;
                self.alert_fade_start = None;
                self.alert_fade_kind = AlertFadeKind::None;
                self.alert_opacity = 1.0;
            } else if let Some(next) = next_alert {
                self.showing_alert = Some(next);
                self.alert_fade_start = Some(now);
                if next.is_recording_or_capturing() {
                    if self.recording_started_at.is_none() {
                        self.recording_started_at = Some(now);
                    }
                    self.alert_fade_kind = AlertFadeKind::RecordingPulse;
                } else {
                    self.alert_fade_kind = AlertFadeKind::FadeIn;
                }
            } else {
                // Fading out previous indicator.
                self.showing_alert = prev;
                self.alert_fade_start = Some(now);
                if let Some(started) = self.recording_started_at.take() {
                    let held = now.saturating_duration_since(started).as_secs_f32();
                    let delay = (ALERT_MIN_HOLD_SECS - held).max(ALERT_FADE_OUT_SECS);
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "delay is clamped >= ALERT_FADE_OUT_SECS and <= ALERT_MIN_HOLD_SECS"
                    )]
                    let ms = (delay * 1000.0).round() as u32;
                    self.alert_fade_kind = AlertFadeKind::FadeOut(ms);
                } else {
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        reason = "ALERT_FADE_OUT_SECS is a positive constant (1.0 s)"
                    )]
                    let ms = (ALERT_FADE_OUT_SECS * 1000.0).round() as u32;
                    self.alert_fade_kind = AlertFadeKind::FadeOut(ms);
                }
            }
        }
    }

    fn start_favicon_size_anim(&mut self, to: f32, now: Instant) {
        if (self.favicon_size - to).abs() < 0.01 {
            self.favicon_size = to;
            self.favicon_anim_start = None;
            return;
        }
        self.favicon_anim_from = self.favicon_size;
        self.favicon_anim_to = to;
        self.favicon_anim_start = Some(now);
    }

    /// Advances running icon/alert animations to `now`.
    fn tick(&mut self, now: Instant) {
        if let Some(start) = self.favicon_anim_start {
            let t = (now.saturating_duration_since(start).as_secs_f32() / FAVICON_SIZE_ANIM_SECS)
                .clamp(0.0, 1.0);
            if t >= 1.0 {
                self.favicon_size = self.favicon_anim_to;
                self.favicon_anim_start = None;
            } else {
                let eased = ease_in_quad(t);
                self.favicon_size = self.favicon_anim_from
                    + (self.favicon_anim_to - self.favicon_anim_from) * eased;
            }
        }

        if let Some(start) = self.crash_start {
            let t = (now.saturating_duration_since(start).as_secs_f32() / CRASH_ANIM_SECS)
                .clamp(0.0, 1.0);
            if t >= 1.0 {
                self.show_crashed = true;
                self.hiding_fraction = 0.0;
                self.crash_start = None;
            } else if t < 0.5 {
                self.hiding_fraction = t * 2.0;
            } else {
                self.show_crashed = true;
                self.hiding_fraction = 1.0 - (t - 0.5) * 2.0;
            }
        }

        if let Some(start) = self.alert_fade_start {
            let elapsed = now.saturating_duration_since(start).as_secs_f32();
            match self.alert_fade_kind {
                AlertFadeKind::None => {
                    self.alert_fade_start = None;
                }
                AlertFadeKind::FadeIn => {
                    let t = (elapsed / ALERT_FADE_IN_SECS).clamp(0.0, 1.0);
                    self.alert_opacity = ease_in_quad(t);
                    if t >= 1.0 {
                        self.alert_opacity = 1.0;
                        self.alert_fade_start = None;
                        self.alert_fade_kind = AlertFadeKind::None;
                    }
                }
                AlertFadeKind::FadeOut(ms) => {
                    let dur = (ms as f32 / 1000.0).max(ALERT_FADE_OUT_SECS);
                    let t = (elapsed / dur).clamp(0.0, 1.0);
                    self.alert_opacity = 1.0 - ease_in_quad(t);
                    if t >= 1.0 {
                        self.alert_opacity = 0.0;
                        self.showing_alert = None;
                        self.alert_fade_start = None;
                        self.alert_fade_kind = AlertFadeKind::None;
                    }
                }
                AlertFadeKind::RecordingPulse => {
                    if elapsed >= RECORDING_PULSE_TOTAL_SECS {
                        self.alert_opacity = 1.0;
                        self.alert_fade_start = None;
                        self.alert_fade_kind = AlertFadeKind::None;
                    } else {
                        let cycle = ALERT_FADE_IN_SECS + ALERT_FADE_OUT_SECS;
                        let pos = elapsed % cycle;
                        if elapsed >= 2.0 * cycle {
                            let t = (pos / ALERT_FADE_IN_SECS).clamp(0.0, 1.0);
                            self.alert_opacity = ease_in_quad(t);
                        } else if pos < ALERT_FADE_IN_SECS {
                            self.alert_opacity = ease_in_quad(pos / ALERT_FADE_IN_SECS);
                        } else {
                            let out_t = (pos - ALERT_FADE_IN_SECS) / ALERT_FADE_OUT_SECS;
                            self.alert_opacity = 1.0 - ease_in_quad(out_t);
                        }
                    }
                }
            }
        }
    }

    /// Current spinning throbber `(start_angle_deg, sweep_angle_deg)` matching
    /// `CalculateThrobberSpinningState` (`ui/gfx/paint_throbber.cc:69-105`).
    #[must_use]
    pub(crate) fn throbber_state(&self, now: Instant) -> Option<(f32, f32)> {
        let start = self.loading_start?;
        let elapsed = now.saturating_duration_since(start).as_secs_f32();
        let base_start = (elapsed / ROTATION_TIME_SECS) * 360.0;
        let elapsed_ratio = elapsed / ARC_TIME_SECS;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "bounded animation elapsed ratio mod 8 fits easily in i64"
        )]
        let sweep_frame = elapsed_ratio.floor() as i64;
        let arc_progress = elapsed_ratio - sweep_frame as f32;
        let mut sweep = MAX_ARC_DEGREES * FAST_OUT_SLOW_IN.evaluate(arc_progress);
        if sweep_frame % 2 == 0 {
            sweep -= MAX_ARC_DEGREES;
        }
        let mut start_angle = base_start;
        if (0.0..MIN_SWEEP_DEGREES).contains(&sweep) {
            start_angle -= MIN_SWEEP_DEGREES - sweep;
            sweep = MIN_SWEEP_DEGREES;
        } else if (-MIN_SWEEP_DEGREES..=0.0).contains(&sweep) {
            start_angle += -MIN_SWEEP_DEGREES - sweep;
            sweep = -MIN_SWEEP_DEGREES;
        }
        let rot_keyframe = (sweep_frame / 2).rem_euclid(4);
        start_angle += rot_keyframe as f32 * MAX_ARC_DEGREES;
        Some((start_angle, sweep))
    }
}

/// Retains [`TabIconState`] entries for visible horizontal tabs.
#[derive(Default)]
pub(crate) struct TabIconAnimations {
    entries: HashMap<TabId, TabIconState>,
    active_count: usize,
}

impl TabIconAnimations {
    /// Whether any tab icon, throbber, crash animation, or alert fade needs
    /// another frame.
    #[must_use]
    pub(crate) const fn is_animating(&self) -> bool {
        self.active_count > 0
    }

    /// Synchronizes icon/alert state for `tab` and returns a snapshot copy.
    pub(crate) fn sync_tab(
        &mut self,
        tab: TabId,
        flags: Flags<TabFlag>,
        has_custom_favicon: bool,
        now: Instant,
    ) -> TabIconState {
        if let Some(entry) = self.entries.get_mut(&tab) {
            let was_anim = entry.is_animating();
            entry.sync(flags, has_custom_favicon, now);
            let is_anim = entry.is_animating();
            if is_anim && !was_anim {
                self.active_count += 1;
            } else if was_anim && !is_anim {
                self.active_count = self.active_count.saturating_sub(1);
            }
            return entry.clone();
        }
        let state = TabIconState::initial(flags, has_custom_favicon, now);
        if state.is_animating() {
            self.active_count += 1;
        }
        self.entries.insert(tab, state.clone());
        state
    }

    /// Prunes entries for tabs no longer present and refreshes `active_count`.
    pub(crate) fn retain_tabs(&mut self, keep: impl Fn(TabId) -> bool) {
        self.entries.retain(|&id, _| keep(id));
        self.active_count = self.entries.values().filter(|s| s.is_animating()).count();
    }

    /// Advances all running icon/alert animations to `now`.
    pub(crate) fn tick(&mut self, now: Instant) -> bool {
        if self.active_count == 0 {
            return false;
        }
        let mut running = 0usize;
        for state in self.entries.values_mut() {
            state.tick(now);
            if state.is_animating() {
                running += 1;
            }
        }
        self.active_count = running;
        true
    }
}

/// Whether click-to-mute is allowed on the alert indicator
/// (`alert_indicator_button.cc:86, 282-283`).
#[must_use]
pub(crate) fn can_toggle_mute(
    alert: Option<TabAlert>,
    is_active: bool,
    tab_width: f32,
    indicator_width: f32,
) -> bool {
    let Some(alert) = alert else {
        return false;
    };
    if !alert.is_audio() {
        return false;
    }
    is_active || tab_width >= indicator_width * MUTE_TOGGLE_MIN_WIDTH_FACTOR
}

/// Renders the horizontal tab icon slot with loading throbber, crashed icon
/// transition, and pinned attention dot (`tab_icon.cc:227-353`).
#[expect(
    clippy::too_many_arguments,
    reason = "tab icon slot needs favicon, animated state, colours, dot halo, size, RTL, and timestamp"
)]
pub(crate) fn render_tab_icon_slot(
    favicon: Option<Arc<RenderImage>>,
    state: &TabIconState,
    has_attention: bool,
    icon_color: Rgba,
    accent_color: Rgba,
    halo_color: Rgba,
    surface: IconSurface,
    icon_size: Pixels,
    content_opacity: f32,
    rtl: bool,
    now: Instant,
) -> AnyElement {
    let size_f = f32::from(icon_size);
    let show_loading = state.loading;
    let show_crashed = state.show_crashed;
    let show_attention = !show_loading && !show_crashed && has_attention;

    let base_icon = if show_crashed {
        IconView::new(Icon::Role(IconRole::Warning))
            .size(icon_size)
            .color(icon_color)
            .surface(surface)
            .into_any_element()
    } else if show_loading {
        // Hide default globe fallback during loading (`tab_icon.cc:386-388`);
        // shrink custom favicon inside the spinner ring (`tab_icon.cc:398-402`).
        if let Some(image) = favicon {
            let inner = (size_f - 2.0 * LOADING_FAVICON_INSET_DP).max(4.0);
            div()
                .size(icon_size)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    img(image)
                        .w(px(inner))
                        .h(px(inner))
                        .rounded_full()
                        .object_fit(gpui::ObjectFit::Contain),
                )
                .into_any_element()
        } else {
            div().size(icon_size).into_any_element()
        }
    } else {
        render_site_icon(favicon, icon_color, surface, icon_size)
    };

    let y_shift = state.hiding_fraction * size_f;
    let icon_layer = if y_shift.abs() > 0.1 {
        div()
            .absolute()
            .left_0()
            .top(px(y_shift))
            .size(icon_size)
            .child(base_icon)
    } else {
        div().size(icon_size).child(base_icon)
    };

    let spinner_overlay = show_loading.then(|| {
        let arc = state.throbber_state(now);
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let Some((start_deg, sweep_deg)) = arc else {
                    return;
                };
                if let Some(path) = build_throbber_arc(bounds, start_deg, sweep_deg) {
                    window.paint_path(path, accent_color);
                }
            },
        )
        .absolute()
        .inset_0()
    });

    let attention_dot = show_attention.then(|| {
        let dot_d = ATTENTION_DOT_RADIUS_DP * 2.0;
        let outer_d = dot_d + 2.0 * ATTENTION_HALO_BORDER_DP;
        let offset = -ATTENTION_HALO_BORDER_DP * 0.5;
        div()
            .absolute()
            .bottom(px(offset))
            .when(rtl, |el| el.left(px(offset)))
            .when(!rtl, |el| el.right(px(offset)))
            .w(px(outer_d))
            .h(px(outer_d))
            .rounded_full()
            .bg(halo_color)
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(dot_d))
                    .h(px(dot_d))
                    .rounded_full()
                    .bg(accent_color),
            )
    });

    let clip_slot = state.crash_start.is_some();
    let content = div()
        .relative()
        .size(icon_size)
        .opacity(content_opacity)
        .when(clip_slot, Styled::overflow_hidden)
        .child(icon_layer)
        .children(spinner_overlay)
        .children(attention_dot);

    content.into_any_element()
}

/// Renders the tab alert indicator (audio, muted, recording, capturing) with
/// host fade opacity and optional click-to-mute toggle.
#[expect(
    clippy::too_many_arguments,
    reason = "alert button needs tab id, alert state, fade opacity, toggle gate, colours, and size"
)]
pub(crate) fn render_alert_indicator(
    tab_id: TabId,
    state: &TabIconState,
    is_active: bool,
    tab_width: f32,
    icon_size: Pixels,
    icon_color: Rgba,
    accent_color: Rgba,
    surface: IconSurface,
    content_opacity: f32,
    on_toggle_mute: impl Fn(TabId, bool, &mut gpui::Window, &mut gpui::App) + 'static,
) -> Option<AnyElement> {
    let showing = state.showing_alert?;
    let opacity = (state.alert_opacity * content_opacity).clamp(0.0, 1.0);
    if opacity <= 0.01 {
        return None;
    }

    let color = if showing.is_recording_or_capturing() {
        accent_color
    } else {
        icon_color
    };

    let size_f = f32::from(icon_size);
    let interactive = can_toggle_mute(state.alert, is_active, tab_width, size_f);
    if interactive {
        let next_muted = state.alert == Some(TabAlert::Audible);
        let label = if next_muted {
            t!("tabs-mute-tab")
        } else {
            t!("tabs-unmute-tab")
        };
        return Some(
            div()
                .flex_none()
                .opacity(opacity)
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    IconButton::new(
                        ("h-tab-alert", tab_id.get()),
                        Icon::Role(showing.icon_role()),
                        label,
                    )
                    .size(icon_size)
                    .icon_size(icon_size)
                    .color(color)
                    .surface(surface)
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        on_toggle_mute(tab_id, next_muted, window, cx);
                    }),
                )
                .into_any_element(),
        );
    }

    Some(
        div()
            .flex_none()
            .size(icon_size)
            .opacity(opacity)
            .flex()
            .items_center()
            .justify_center()
            .child(
                IconView::new(Icon::Role(showing.icon_role()))
                    .size(icon_size)
                    .color(color)
                    .surface(surface),
            )
            .into_any_element(),
    )
}

/// Builds a stroked circular arc path matching `PaintArc`
/// (`ui/gfx/paint_throbber.cc:34-65`).
fn build_throbber_arc(
    bounds: Bounds<Pixels>,
    start_deg: f32,
    sweep_deg: f32,
) -> Option<gpui::Path> {
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    let radius = (w.min(h) - THROBBER_STROKE_DP) * 0.5;
    if radius <= 1.0 || sweep_deg.abs() < 0.5 {
        return None;
    }
    let cx = f32::from(bounds.origin.x) + w * 0.5;
    let cy = f32::from(bounds.origin.y) + h * 0.5;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "sweep_deg is bounded to <= 270° and clamped to 4..=28"
    )]
    let steps = ((sweep_deg.abs() / 12.0).ceil() as usize).clamp(4, 28);
    let start_rad = start_deg.to_radians();
    let sweep_rad = sweep_deg.to_radians();

    let mut builder = PathBuilder::stroke(px(THROBBER_STROKE_DP));
    for i in 0..=steps {
        let frac = i as f32 / steps as f32;
        let angle = start_rad + sweep_rad * frac;
        let x = cx + radius * angle.cos();
        let y = cy + radius * angle.sin();
        if i == 0 {
            builder.move_to(point(px(x), px(y)));
        } else {
            builder.line_to(point(px(x), px(y)));
        }
    }
    builder.build().ok()
}
