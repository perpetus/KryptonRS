//! Window splitter / compact edge hover pill indicator
//! (ported from `native_motion.cpp:111-162`).

use std::time::Instant;

use gpui::prelude::*;
use gpui::{App, IntoElement, Pixels, RenderOnce, Window, div, px};
use kr_ui::{ActiveTheme as _, Appearance, tokens::chrome::WINDOW_HANDLES};

/// Retained fade state for a [`HoverHandle`] so opacity animates over
/// `motion.fast_ms` and stops cleanly at rest (zero idle CPU).
#[derive(Clone, Debug)]
pub(crate) struct HoverHandleState {
    shown: bool,
    from: f32,
    to: f32,
    started_at: Option<Instant>,
    duration_secs: f32,
}

impl Default for HoverHandleState {
    fn default() -> Self {
        Self {
            shown: false,
            from: 0.0,
            to: 0.0,
            started_at: None,
            duration_secs: 0.0,
        }
    }
}

impl HoverHandleState {
    /// Updates target visibility, starting a `motion.fast_ms` fade when motion
    /// is enabled or snapping immediately otherwise (`native_motion.cpp:145-162`).
    pub(crate) fn set_shown(&mut self, shown: bool, animate: bool, duration_secs: f32) -> bool {
        if self.shown == shown {
            return false;
        }
        let current = self.opacity();
        self.shown = shown;
        let target = if shown { 1.0 } else { 0.0 };
        if animate && duration_secs > 0.0 {
            self.from = current;
            self.to = target;
            self.started_at = Some(Instant::now());
            self.duration_secs = duration_secs;
        } else {
            self.from = target;
            self.to = target;
            self.started_at = None;
            self.duration_secs = 0.0;
        }
        true
    }

    /// Evaluates current opacity and clears the active transition once settled.
    pub(crate) fn sample(&mut self) -> (f32, bool) {
        let Some(started) = self.started_at else {
            return (self.to, false);
        };
        let elapsed = started.elapsed().as_secs_f32();
        if self.duration_secs <= 0.0 || elapsed >= self.duration_secs {
            self.from = self.to;
            self.started_at = None;
            return (self.to, false);
        }
        let t = (elapsed / self.duration_secs).clamp(0.0, 1.0);
        (self.from + (self.to - self.from) * t, true)
    }

    /// Current opacity without mutating state.
    #[must_use]
    pub(crate) fn opacity(&self) -> f32 {
        let Some(started) = self.started_at else {
            return self.to;
        };
        if self.duration_secs <= 0.0 {
            return self.to;
        }
        let t = (started.elapsed().as_secs_f32() / self.duration_secs).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * t
    }
}

/// Vertical pill indicator drawn inside the sidebar splitter (`native_motion.cpp:111-138`).
#[derive(IntoElement)]
pub(crate) struct HoverHandle {
    zone_width: Pixels,
    zone_height: Pixels,
    opacity: f32,
}

impl HoverHandle {
    pub(crate) const fn vertical(zone_width: Pixels, zone_height: Pixels, opacity: f32) -> Self {
        Self {
            zone_width,
            zone_height,
            opacity,
        }
    }
}

impl RenderOnce for HoverHandle {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.opacity <= 0.001 {
            return div();
        }
        let theme = cx.theme();
        let thickness_f: f32 = WINDOW_HANDLES.thickness.into();
        let inset_f: f32 = WINDOW_HANDLES.inset.into();
        let zw: f32 = self.zone_width.into();
        let zh: f32 = self.zone_height.into();

        // Exact sizing from `HoverHandle::Place` (`native_motion.cpp:121-131`).
        let width = thickness_f.min(zw);
        let height = (zh - 2.0 * inset_f).max(0.0);
        if width <= 0.0 || height <= 0.0 {
            return div();
        }

        let brush = if theme.system.high_contrast {
            theme.palette.text
        } else {
            match theme.appearance {
                Appearance::Dark => WINDOW_HANDLES.dark,
                Appearance::Light => WINDOW_HANDLES.light,
            }
        };

        div()
            .w(px(width))
            .h(px(height))
            .rounded(theme.resolve_radius(WINDOW_HANDLES.thickness / 2.0))
            .bg(brush)
            .opacity(self.opacity)
    }
}
