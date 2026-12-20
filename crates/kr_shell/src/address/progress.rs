//! Inline address pill loading indicator with capsule bottom bar, shimmer
//! wave, radial front glow, and comet-head streak (`address_progress.cpp:31-476, 665-934`).
//!
//! Precomputes gradient/glow/spark `RenderImage` strips once per palette and
//! scale factor; zero frames run while idle or finished.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::Duration,
    time::Instant,
};

use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Corners, Entity, ImageFrame, IntoElement, Pixels, RenderImage,
    RenderOnce, Rgba, Subscription, Window, canvas, div, linear_color_stop, linear_gradient, point,
    px, size,
};
use kr_core::{
    core::{color::Color, ids::TabId},
    model::loading_progress::LoadPhase,
    presentation::loading_progress::{LoadingProgressTheme, present_loading_progress},
};
use kr_ui::{
    ActiveTheme as _, Appearance,
    compositor_progress::{ProgressTrack, ProgressVisualSpec},
    tokens::{
        motion::{MotionSpeed, curves},
        search::{LOADING_PROGRESS, LOADING_STREAK},
    },
};

use super::{
    progress_glow::{GlowSample, ProgressGlow},
    text_shine::ShineClock,
};

use crate::{DirtySignal, chrome::backdrop::core_color_to_rgba, session::ShellSession};

#[derive(Clone, Copy, PartialEq, Eq)]
struct StreakCacheKey {
    primary: u32,
    secondary: u32,
    foreground: u32,
    scale_bits: u32,
    rtl: bool,
}

#[derive(Clone)]
struct CachedStreakSprites {
    key: StreakCacheKey,
    head: Arc<RenderImage>,
    glow: Arc<RenderImage>,
    spark: Arc<RenderImage>,
    shimmer: Arc<RenderImage>,
}

/// Session-owned entity tracking active navigation loading progress animations
/// and cached comet-head / shimmer `RenderImage` strips.
pub(crate) struct AddressProgressState {
    session: gpui::WeakEntity<ShellSession>,
    last_tab: Option<TabId>,
    last_session: u64,
    last_phase: LoadPhase,
    last_rtl: bool,
    visible: bool,
    requested_visible: bool,
    finishing: bool,
    ended: bool,
    progress_from: f32,
    progress_target: f32,
    pending_progress: f32,
    progress_current: f32,
    progress_started: Option<Instant>,
    fade_from: f32,
    fade_target: f32,
    fade_started: Option<Instant>,
    shimmer_started: Option<Instant>,
    text_shine: Option<ShineClock>,
    pulse_started: Option<Instant>,
    streak_exit_started: Option<Instant>,
    animations_enabled: bool,
    motion_speed: MotionSpeed,
    cached_sprites: Option<CachedStreakSprites>,
    native_deadline: Option<Instant>,
    _subscriptions: [Subscription; 2],
}

impl AddressProgressState {
    pub(crate) fn new(
        session: gpui::WeakEntity<ShellSession>,
        signal: &Entity<DirtySignal>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = [
            cx.observe(signal, |this, _, cx| this.sync_from_session(cx)),
            cx.observe_global::<kr_ui::Theme>(Self::sync_from_session),
        ];
        Self {
            session,
            last_tab: None,
            last_session: 0,
            last_phase: LoadPhase::Idle,
            last_rtl: false,
            visible: false,
            requested_visible: false,
            finishing: false,
            ended: false,
            progress_from: 0.0,
            progress_target: 0.0,
            pending_progress: 0.0,
            progress_current: 0.0,
            progress_started: None,
            fade_from: 0.0,
            fade_target: 0.0,
            fade_started: None,
            shimmer_started: None,
            text_shine: None,
            pulse_started: None,
            streak_exit_started: None,
            animations_enabled: true,
            motion_speed: MotionSpeed::Standard,
            cached_sprites: None,
            native_deadline: None,
            _subscriptions: subscriptions,
        }
    }

    fn sync_from_session(&mut self, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let theme = cx.theme().clone();
        let high_contrast = theme.system.high_contrast;
        let animate = theme.animations_enabled(cx);
        let speed = theme.customization.motion_speed;
        let session = session_entity.read(cx);
        let layout = session.layout();
        let store = session.store();
        let ws = session.active_workspace_theme();
        let dark = matches!(theme.appearance, Appearance::Dark);
        let presented = present_loading_progress(
            store.navigation(),
            store.command_bar(),
            &layout,
            LoadingProgressTheme {
                accent: Color(0), // Uses `theme.accent` via fallback below when 0.
                text: Color::from_argb(255, 255, 255, 255),
                dark,
                workspace: ws,
            },
        );

        let policy_changed = animate != self.animations_enabled || speed != self.motion_speed;
        let now = Instant::now();
        if policy_changed {
            self.text_shine = None;
        }
        if policy_changed && self.visible {
            let progress = self.sample_progress(now);
            let opacity = self.sample_fade(now);
            self.stop_animations();
            self.progress_current = progress;
            self.progress_target = progress;
            self.fade_target = opacity;
        }
        self.animations_enabled = animate;
        self.motion_speed = speed;

        let new_session =
            self.last_tab != presented.state.tab || self.last_session != presented.state.session;
        let state_changed = new_session
            || self.last_phase != presented.state.phase
            || presented.state.progress > self.pending_progress
            || policy_changed
            || self.last_rtl != store.window().right_to_left
            || presented.visible != self.requested_visible;
        if !state_changed {
            return;
        }

        self.last_rtl = store.window().right_to_left;
        self.last_tab = presented.state.tab;
        self.last_session = presented.state.session;
        self.last_phase = presented.state.phase;
        self.requested_visible = presented.visible;

        if new_session {
            self.hide();
            self.ended = false;
        }

        if !presented.visible || presented.state.phase == LoadPhase::Idle {
            self.hide();
            self.ended = presented.state.phase == LoadPhase::Complete;
            cx.notify();
            return;
        }

        if presented.state.phase == LoadPhase::Complete && (self.ended || !self.visible) {
            self.ended = true;
            return;
        }

        if presented.state.phase == LoadPhase::Loading {
            if !self.visible || new_session || self.finishing {
                self.stop_animations();
                self.text_shine = None;
                let start_progress = if new_session {
                    0.0
                } else {
                    presented.state.progress
                };
                self.progress_from = start_progress;
                self.progress_current = start_progress;
                self.progress_target = start_progress;
                self.pending_progress = start_progress;
                self.visible = true;
                self.ended = false;
                self.start_fade(0.0, 1.0, now);
            } else if policy_changed {
                self.start_fade(self.fade_target, 1.0, now);
            }
            self.animate_progress(presented.state.progress, now);
            if animate && speed.scale() > 0.0 && !high_contrast {
                if self.shimmer_started.is_none() {
                    self.shimmer_started = Some(now);
                    let period = Duration::from_secs_f32(
                        self.duration_ms(LOADING_PROGRESS.shimmer_duration_ms) / 1000.0,
                    );
                    self.text_shine =
                        Some(ShineClock::new(now, period, store.window().right_to_left));
                }
                if self.pulse_started.is_none() {
                    self.pulse_started = Some(now);
                }
            }
        } else if !animate || speed.scale() <= 0.0 {
            self.hide();
            self.ended = true;
        } else if !self.finishing {
            if let Some(shine) = self.text_shine.as_mut() {
                shine.finish(now);
            }
            self.finishing = true;
            self.animate_progress(1.0, now);
            if self.progress_started.is_none() {
                self.start_exit(now);
            }
        }

        cx.notify();
    }

    fn animate_progress(&mut self, target: f32, now: Instant) {
        self.pending_progress = self.pending_progress.max(target.clamp(0.0, 1.0));
        if !self.animations_enabled || self.motion_speed.scale() <= 0.0 {
            self.progress_target = self.pending_progress;
            self.progress_current = self.pending_progress;
        } else if self.progress_started.is_none() && self.pending_progress > self.progress_target {
            // Finish this segment before taking the latest target, as in the
            // composition batch. Intermediate publications are coalesced.
            self.progress_from = self.progress_current;
            self.progress_target = self.pending_progress;
            self.progress_started = Some(now);
        }
    }

    fn start_fade(&mut self, from: f32, to: f32, now: Instant) {
        if !self.animations_enabled || self.motion_speed.scale() <= 0.0 {
            self.fade_from = to;
            self.fade_target = to;
            self.fade_started = None;
            return;
        }
        self.fade_from = from;
        self.fade_target = to;
        self.fade_started = Some(now);
    }

    fn start_exit(&mut self, now: Instant) {
        self.pulse_started = None;
        if self.animations_enabled && self.motion_speed.scale() > 0.0 {
            self.streak_exit_started = Some(now);
            self.start_fade(self.sample_fade(now), 0.0, now);
        } else {
            self.hide();
            self.ended = true;
        }
    }

    fn stop_animations(&mut self) {
        self.native_deadline = None;
        self.progress_started = None;
        self.fade_started = None;
        self.shimmer_started = None;
        self.pulse_started = None;
        self.streak_exit_started = None;
        self.finishing = false;
    }

    fn hide(&mut self) {
        self.text_shine = None;
        self.hide_line();
    }

    fn hide_line(&mut self) {
        self.stop_animations();
        self.visible = false;
        self.fade_from = 0.0;
        self.fade_target = 0.0;
        self.progress_from = 0.0;
        self.progress_current = 0.0;
        self.progress_target = 0.0;
        self.pending_progress = 0.0;
    }

    pub(super) fn text_shine_clock(&self) -> Option<ShineClock> {
        let mut clock = self.text_shine?;
        clock.rtl = self.last_rtl;
        clock.active_at(Instant::now()).then_some(clock)
    }

    pub(crate) const fn right_to_left(&self) -> bool {
        self.last_rtl
    }

    fn duration_ms(&self, base_ms: f32) -> f32 {
        (base_ms * self.motion_speed.scale()).max(0.0)
    }

    fn sample_progress(&self, now: Instant) -> f32 {
        let Some(started) = self.progress_started else {
            return self.progress_current;
        };
        let dur_ms = self.duration_ms(LOADING_PROGRESS.progress_duration_ms);
        if dur_ms <= 0.0 {
            return self.progress_target;
        }
        let elapsed_ms = now.saturating_duration_since(started).as_secs_f32() * 1000.0;
        let t = (elapsed_ms / dur_ms).clamp(0.0, 1.0);
        let eased = curves::LOADING_PROGRESS.evaluate(t);
        self.progress_from + (self.progress_target - self.progress_from) * eased
    }

    fn sample_fade(&self, now: Instant) -> f32 {
        let Some(started) = self.fade_started else {
            return self.fade_target;
        };
        let dur_ms = self.duration_ms(LOADING_PROGRESS.fade_duration_ms);
        if dur_ms <= 0.0 {
            return self.fade_target;
        }
        let elapsed_ms = now.saturating_duration_since(started).as_secs_f32() * 1000.0;
        let t = (elapsed_ms / dur_ms).clamp(0.0, 1.0);
        let eased = curves::LOADING_FADE.evaluate(t);
        self.fade_from + (self.fade_target - self.fade_from) * eased
    }

    /// Advances active animations and returns a frame sample + whether another
    /// animation frame is required (never schedules frames while idle).
    pub(crate) fn step_sample(
        &mut self,
        scale: f32,
        theme: &kr_ui::Theme,
        cx: &Context<Self>,
    ) -> Option<ProgressPaintSample> {
        if !self.visible {
            return None;
        }
        let now = Instant::now();
        let (primary, secondary, foreground) = self.palette(theme, cx)?;
        self.advance_animations(now);
        if !self.visible {
            return None;
        }
        let progress = self.sample_progress(now);
        let opacity = self.sample_fade(now);
        let high_contrast = theme.system.high_contrast;

        let shimmer_t = self.shimmer_started.map(|started| {
            let period_ms = self.duration_ms(LOADING_PROGRESS.shimmer_duration_ms);
            if period_ms <= 0.0 {
                0.0
            } else {
                let elapsed_ms = now.saturating_duration_since(started).as_secs_f32() * 1000.0;
                (elapsed_ms % period_ms) / period_ms
            }
        });

        let pulse = self
            .pulse_started
            .map_or(LOADING_STREAK.resting_pulse, |started| {
                let period_ms = self.duration_ms(2.0 * LOADING_STREAK.pulse_duration_ms);
                if period_ms <= 0.0 {
                    LOADING_STREAK.resting_pulse
                } else {
                    let phase = ((now.saturating_duration_since(started).as_secs_f32() * 1000.0)
                        % period_ms)
                        / period_ms;
                    if phase <= 0.5 {
                        curves::LOADING_STREAK_PULSE.evaluate(phase * 2.0)
                    } else {
                        1.0 - curves::LOADING_STREAK_PULSE.evaluate(phase * 2.0 - 1.0)
                    }
                }
            });

        let streak_exit = self.streak_exit_started.map_or(0.0, |started| {
            let dur_ms = self.duration_ms(LOADING_STREAK.exit_duration_ms);
            if dur_ms <= 0.0 {
                1.0
            } else {
                let t = ((now.saturating_duration_since(started).as_secs_f32() * 1000.0) / dur_ms)
                    .clamp(0.0, 1.0);
                curves::LOADING_STREAK_EXIT.evaluate(t)
            }
        });

        let sprites = if high_contrast {
            None
        } else {
            self.ensure_sprites(primary, secondary, foreground, scale)
        };

        let animating = self.progress_started.is_some()
            || self.fade_started.is_some()
            || self.shimmer_started.is_some()
            || self.pulse_started.is_some()
            || self.streak_exit_started.is_some();

        Some(ProgressPaintSample {
            progress: progress.clamp(0.0, 1.0),
            opacity: opacity.clamp(0.0, 1.0),
            shimmer_t,
            pulse,
            streak_exit,
            high_contrast,
            primary: core_color_to_rgba(primary),
            secondary: core_color_to_rgba(secondary),
            foreground: core_color_to_rgba(foreground),
            sprites,
            animating,
            rtl: self.last_rtl,
        })
    }

    fn advance_animations(&mut self, now: Instant) {
        if self.progress_started.is_some_and(|started| {
            now.saturating_duration_since(started)
                >= self.motion_duration(LOADING_PROGRESS.progress_duration_ms)
        }) {
            self.progress_current = self.progress_target;
            self.progress_started = None;
            if self.pending_progress > self.progress_target {
                self.animate_progress(self.pending_progress, now);
            } else if self.finishing && self.streak_exit_started.is_none() {
                self.start_exit(now);
            }
        }
        if self.fade_started.is_some_and(|started| {
            now.saturating_duration_since(started)
                >= self.motion_duration(LOADING_PROGRESS.fade_duration_ms)
        }) {
            self.fade_from = self.fade_target;
            self.fade_started = None;
            if self.finishing && self.fade_target <= 0.0 {
                self.hide_line();
                self.ended = true;
            }
        }
    }

    fn palette(&mut self, theme: &kr_ui::Theme, cx: &App) -> Option<(Color, Color, Color)> {
        let session_entity = self.session.upgrade()?;
        let session = session_entity.read(cx);
        let layout = session.layout();
        let store = session.store();
        let presented = present_loading_progress(
            store.navigation(),
            store.command_bar(),
            &layout,
            LoadingProgressTheme {
                accent: rgba_to_argb(theme.accent),
                text: rgba_to_argb(theme.chrome_ink.text),
                dark: matches!(theme.appearance, Appearance::Dark),
                workspace: session.active_workspace_theme(),
            },
        );
        if !session.presented() || !presented.visible || presented.state.phase == LoadPhase::Idle {
            self.hide();
            return None;
        }
        let primary = if theme.system.high_contrast || presented.primary.a() == 0 {
            rgba_to_argb(theme.accent)
        } else {
            presented.primary
        }
        .with_alpha(255);
        let foreground = if presented.foreground.a() == 0 {
            primary
        } else {
            presented.foreground
        };
        let secondary = if presented.secondary.a() > 0 {
            presented.secondary.with_alpha(255)
        } else {
            kr_core::core::color::mix(primary, foreground, LOADING_PROGRESS.secondary_mix)
        };
        Some((primary, secondary, foreground))
    }

    fn motion_duration(&self, ms: f32) -> Duration {
        Duration::from_secs_f32(self.duration_ms(ms) / 1000.0)
    }

    pub(super) fn compositor_eligible(&self, sidebar: bool, cx: &App) -> bool {
        self.visible
            && self.session.upgrade().is_some_and(|session| {
                let layout = session.read(cx).layout();
                if sidebar {
                    !layout.sidebar_overlays
                } else {
                    !layout.toolbar_overlays
                }
            })
    }

    pub(super) fn native_sample(&mut self, cx: &Context<Self>) -> Option<ProgressVisualSpec> {
        if !self.visible {
            return None;
        }
        let (primary, secondary, foreground) = self.palette(cx.theme(), cx)?;
        let now = Instant::now();
        self.advance_animations(now);
        if !self.visible {
            return None;
        }
        self.schedule_native_boundary(cx);
        let solid = cx.theme().system.high_contrast;
        Some(ProgressVisualSpec {
            progress: ProgressTrack {
                from: self.progress_from,
                to: self.progress_target,
                started: self.progress_started,
                duration: self.motion_duration(LOADING_PROGRESS.progress_duration_ms),
            },
            opacity: ProgressTrack {
                from: self.fade_from,
                to: self.fade_target,
                started: self.fade_started,
                duration: self.motion_duration(LOADING_PROGRESS.fade_duration_ms),
            },
            exit: ProgressTrack {
                from: 0.0,
                to: f32::from(u8::from(self.streak_exit_started.is_some())),
                started: self.streak_exit_started,
                duration: self.motion_duration(LOADING_STREAK.exit_duration_ms),
            },
            wave: self.shimmer_started.filter(|_| !solid).map(|started| {
                (
                    started,
                    self.motion_duration(LOADING_PROGRESS.shimmer_duration_ms),
                )
            }),
            pulse: self.pulse_started.filter(|_| !solid).map(|started| {
                (
                    started,
                    self.motion_duration(2.0 * LOADING_STREAK.pulse_duration_ms),
                )
            }),
            primary: core_color_to_rgba(primary),
            secondary: core_color_to_rgba(secondary),
            foreground: core_color_to_rgba(foreground),
            high_contrast: solid,
            rtl: self.last_rtl,
        })
    }

    fn schedule_native_boundary(&mut self, cx: &Context<Self>) {
        // Finite commands only: one wake to commit the next latest progress
        // target or end the fade. The looping wave and pulse never wake GPUI.
        let progress_end = self
            .progress_started
            .map(|start| start + self.motion_duration(LOADING_PROGRESS.progress_duration_ms));
        let fade_end = self
            .fade_started
            .filter(|_| self.fade_target <= 0.0)
            .map(|start| start + self.motion_duration(LOADING_PROGRESS.fade_duration_ms));
        let deadline = progress_end.into_iter().chain(fade_end).min();
        if self.native_deadline == deadline {
            return;
        }
        self.native_deadline = deadline;
        let Some(deadline) = deadline else {
            return;
        };
        cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .timer(deadline.saturating_duration_since(Instant::now()))
                .await;
            drop(weak.update(cx, |state, cx| {
                if state.native_deadline == Some(deadline) {
                    state.native_deadline = None;
                    state.advance_animations(Instant::now().max(deadline));
                    cx.notify();
                }
            }));
        })
        .detach();
    }

    fn ensure_sprites(
        &mut self,
        primary: Color,
        secondary: Color,
        foreground: Color,
        scale: f32,
    ) -> Option<CachedStreakSprites> {
        let key = StreakCacheKey {
            primary: primary.0,
            secondary: secondary.0,
            foreground: foreground.0,
            scale_bits: scale.to_bits(),
            rtl: self.last_rtl,
        };
        if let Some(existing) = &self.cached_sprites
            && existing.key == key
        {
            return Some(existing.clone());
        }
        let built = build_streak_sprites(key, primary, foreground, scale)?;
        self.cached_sprites = Some(built.clone());
        Some(built)
    }
}

/// Frame snapshot sampled cleanly for painting the address loading indicator.
#[derive(Clone)]
pub(crate) struct ProgressPaintSample {
    progress: f32,
    opacity: f32,
    shimmer_t: Option<f32>,
    pulse: f32,
    streak_exit: f32,
    high_contrast: bool,
    primary: Rgba,
    secondary: Rgba,
    foreground: Rgba,
    sprites: Option<CachedStreakSprites>,
    animating: bool,
    rtl: bool,
}

/// View wrapper rendering the cached address loading bar, shimmer, glow, and
/// comet-head streak (`chrome_header.cpp:271`, `address_progress.cpp:158-476`).
#[derive(IntoElement)]
pub(crate) struct AddressProgressView {
    entity: Entity<AddressProgressState>,
    radius: Pixels,
}

impl AddressProgressView {
    pub(crate) const fn new(entity: Entity<AddressProgressState>, radius: Pixels) -> Self {
        Self { entity, radius }
    }
}

impl RenderOnce for AddressProgressView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        let scale = window.scale_factor().max(1.0);
        let entity_for_next = self.entity.clone();
        let sample = self
            .entity
            .update(cx, |state, cx| state.step_sample(scale, &theme, cx));
        let Some(sample) = sample else {
            return div().into_any_element();
        };
        if sample.animating {
            window.on_next_frame(move |_, cx| {
                entity_for_next.update(cx, |_, cx| cx.notify());
            });
        }

        let radius = self.radius;
        let corners = Corners::all(radius);
        let glow = window.use_keyed_state("progress-capsule-glow", cx, |_, _| {
            Rc::new((Cell::new(None), RefCell::new(ProgressGlow::default())))
        });
        let glow = Rc::clone(glow.read(cx));
        let source = (!sample.high_contrast && sample.sprites.is_some()).then_some(GlowSample {
            progress: sample.progress,
            shimmer: sample.shimmer_t,
            accent: sample.primary,
            leading: lerp_rgba(sample.primary, sample.secondary, sample.progress),
            foreground: sample.foreground,
            rtl: sample.rtl,
        });
        let texture = source.and_then(|source| {
            let owner = Rc::downgrade(&glow);
            window.on_next_frame(move |window, _| {
                if let Some(glow) = owner.upgrade()
                    && let Some(bounds) = glow.0.get()
                {
                    let had_texture = glow.1.borrow().texture().is_some();
                    if glow
                        .1
                        .borrow_mut()
                        .draw(bounds, radius, source, window)
                        .is_some()
                        && !had_texture
                    {
                        window.refresh();
                    }
                }
            });
            glow.1.borrow().texture()
        });
        div()
            .absolute()
            .inset_0()
            .rounded(radius)
            .overflow_hidden()
            .opacity(sample.opacity)
            .child(
                canvas(
                    move |bounds, _, _| glow.0.set(Some(bounds)),
                    move |bounds, (), window, _| {
                        if let Some(texture) = texture {
                            drop(window.paint_dynamic_texture(bounds, texture));
                        }
                        paint_address_progress(bounds, corners, &sample, window);
                    },
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }
}

fn paint_address_progress(
    bounds: Bounds<Pixels>,
    corners: Corners<Pixels>,
    sample: &ProgressPaintSample,
    window: &mut Window,
) {
    let w = f32::from(bounds.size.width).max(0.0);
    let h = f32::from(bounds.size.height).max(0.0);
    if w <= 0.0 || h <= 0.0 {
        return;
    }

    let leading_x =
        |x: f32, width: f32| bounds.origin.x + px(if sample.rtl { w - x - width } else { x });
    let bar_h = f32::from(LOADING_PROGRESS.bar_height).min(h);
    let bar_w = (w * sample.progress).clamp(0.0, w);
    let line_alpha = if sample.high_contrast {
        1.0
    } else {
        LOADING_PROGRESS.line_opacity
    };

    if sample.high_contrast || sample.sprites.is_none() {
        if bar_w > 0.0 && bar_h > 0.0 {
            let color = Rgba {
                a: sample.primary.a * line_alpha,
                ..sample.primary
            };
            window.paint_quad(gpui::fill(
                Bounds::new(
                    point(
                        leading_x(0.0, bar_w),
                        bounds.origin.y + px((h - bar_h).max(0.0)),
                    ),
                    size(px(bar_w), px(bar_h)),
                ),
                color,
            ));
        }
        return;
    }

    let Some(sprites) = &sample.sprites else {
        return;
    };

    let front_x = bar_w;
    // Bottom progress line gradient (`address_progress.cpp:173-183, 690-696`).
    if bar_w > 0.0 && bar_h > 0.0 {
        let bar_bounds = Bounds::new(
            point(
                leading_x(0.0, bar_w),
                bounds.origin.y + px((h - bar_h).max(0.0)),
            ),
            size(px(bar_w), px(bar_h)),
        );
        let leading = lerp_rgba(sample.primary, sample.secondary, sample.progress);
        let from_color = Rgba {
            a: leading.a * line_alpha,
            ..leading
        };
        let to_color = Rgba {
            a: sample.primary.a * line_alpha,
            ..sample.primary
        };
        window.paint_quad(gpui::fill(
            bar_bounds,
            linear_gradient(
                if sample.rtl { 270.0 } else { 90.0 },
                linear_color_stop(from_color, 0.0),
                linear_color_stop(to_color, 1.0),
            ),
        ));

        // Moving shimmer wave across the filled progress line (`address_progress.cpp:185-196`).
        if let Some(phase) = sample.shimmer_t {
            let wave_start = LOADING_PROGRESS.wave_start
                + (LOADING_PROGRESS.wave_end - LOADING_PROGRESS.wave_start) * phase;
            let wave_x = bar_w * wave_start;
            let wave_w = bar_w * LOADING_PROGRESS.wave_width;
            let wave_bounds = Bounds::new(
                point(leading_x(wave_x, wave_w), bar_bounds.origin.y),
                size(px(wave_w), px(bar_h)),
            );
            window.with_element_opacity(Some(line_alpha), |window| {
                drop(window.paint_image(
                    bar_bounds,
                    wave_bounds,
                    Corners::default(),
                    Arc::clone(&sprites.shimmer),
                    0,
                    false,
                ));
            });
        }
    }

    // Comet-head streak (`address_progress.cpp:383-415`): glow, spark, and head strips.
    let s = LOADING_STREAK;
    if s.enabled {
        let head_x = front_x + sample.streak_exit * f32::from(s.head_width + s.exit_outset);
        let head_w = f32::from(s.head_width);
        let glow_w = head_w + f32::from(s.glow_overshoot);
        let glow_h = f32::from(s.glow_extent);
        let spark_r = f32::from(s.spark_radius + s.spark_spread);
        let bar_s_h = f32::from(s.bar_height);

        let glow_opacity =
            s.glow_min_opacity + (s.glow_max_opacity - s.glow_min_opacity) * sample.pulse;
        let head_opacity =
            s.head_min_opacity + (s.head_max_opacity - s.head_min_opacity) * sample.pulse;
        let glow_rect = Bounds::new(
            point(
                leading_x(head_x - head_w, glow_w),
                bounds.origin.y + px(h - glow_h),
            ),
            size(px(glow_w), px(glow_h)),
        );
        window.with_element_opacity(Some(glow_opacity * s.glow_peak), |window| {
            drop(window.paint_image(
                bounds,
                glow_rect,
                corners,
                Arc::clone(&sprites.glow),
                0,
                false,
            ));
        });
        let spark_rect = Bounds::new(
            point(
                leading_x(head_x - spark_r, 2.0 * spark_r),
                bounds.origin.y + px(h - bar_s_h / 2.0 - spark_r),
            ),
            size(px(2.0 * spark_r), px(2.0 * spark_r)),
        );
        window.with_element_opacity(Some(glow_opacity), |window| {
            drop(window.paint_image(
                bounds,
                spark_rect,
                corners,
                Arc::clone(&sprites.spark),
                0,
                false,
            ));
        });
        window.with_element_opacity(Some(head_opacity), |window| {
            for strip_h in [s.bar_height, s.shine_height] {
                let strip_rect = Bounds::new(
                    point(
                        leading_x(head_x - head_w, head_w),
                        bounds.origin.y + px(h - bar_s_h),
                    ),
                    size(px(head_w), strip_h),
                );
                drop(window.paint_image(
                    bounds,
                    strip_rect,
                    corners,
                    Arc::clone(&sprites.head),
                    0,
                    false,
                ));
            }
        });
    }
}

pub(super) fn lerp_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped RGBA channels [0, 1] convert cleanly to u8"
)]
fn rgba_to_argb(rgba: Rgba) -> Color {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::from_argb(byte(rgba.a), byte(rgba.r), byte(rgba.g), byte(rgba.b))
}

pub(super) fn sample_stops(positions: &[f32], values: &[f32], t: f32) -> f32 {
    let (Some((&p_first, p_tail)), Some((&v_first, v_tail))) =
        (positions.split_first(), values.split_first())
    else {
        return 0.0;
    };
    let t = t.clamp(0.0, 1.0);
    let mut p_prev = p_first;
    let mut v_prev = v_first;
    for (&p_cur, &v_cur) in p_tail.iter().zip(v_tail.iter()) {
        if t <= p_cur {
            let span = (p_cur - p_prev).max(1e-6);
            let frac = (t - p_prev) / span;
            return v_prev + (v_cur - v_prev) * frac;
        }
        p_prev = p_cur;
        v_prev = v_cur;
    }
    v_prev
}

fn make_bgra_image(
    width: u32,
    height: u32,
    fill: impl Fn(u32, u32) -> [u8; 4],
) -> Option<Arc<RenderImage>> {
    let w = width.max(1);
    let h = height.max(1);
    let stride = (w as usize) * 4;
    let mut bytes = vec![0_u8; stride * (h as usize)];
    for (y, row) in bytes.chunks_exact_mut(stride).enumerate() {
        let y_u32 = u32::try_from(y).unwrap_or(u32::MAX);
        for (x, px_slot) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x_u32 = u32::try_from(x).unwrap_or(u32::MAX);
            px_slot.copy_from_slice(&fill(x_u32, y_u32));
        }
    }
    let frame = ImageFrame::from_bgra(w, h, bytes, Duration::ZERO).ok()?;
    Some(Arc::new(RenderImage::from_frames([frame])))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped DIP/scale bitmap dimensions and normalized bytes"
)]
fn build_streak_sprites(
    key: StreakCacheKey,
    primary: Color,
    foreground: Color,
    scale: f32,
) -> Option<CachedStreakSprites> {
    let s = LOADING_STREAK;
    let shine =
        kr_core::core::color::mix(primary, Color(0xFFFF_FFFF), s.shine_white_mix).with_alpha(255);
    let head_w_dip = f32::from(s.head_width);
    let glow_overshoot = f32::from(s.glow_overshoot);
    let glow_w_dip = head_w_dip + glow_overshoot;

    let head_w = (head_w_dip * scale).round().max(1.0) as u32;
    let head_h = (f32::from(s.bar_height) * scale).ceil().max(1.0) as u32;
    let glow_w = (glow_w_dip * scale).round().max(1.0) as u32;
    let glow_h = (f32::from(s.glow_extent) * scale).ceil().max(1.0) as u32;
    let spark_d = ((2.0 * f32::from(s.spark_radius + s.spark_spread)) * scale)
        .ceil()
        .max(2.0) as u32;

    let sweep_x = |x: u32, width: u32| {
        let fraction = (x as f32 + 0.5) / width as f32;
        if key.rtl { 1.0 - fraction } else { fraction }
    };
    let head = make_bgra_image(head_w, head_h, |x, _| {
        let t = sweep_x(x, head_w);
        let alpha = sample_stops(&s.gradient_positions, &s.head_opacity, t);
        let c = if t > 0.82 {
            let k = ((t - 0.82) / 0.18).clamp(0.0, 1.0);
            kr_core::core::color::mix(primary, shine, k)
        } else {
            primary
        };
        [
            c.b(),
            c.g(),
            c.r(),
            (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
        ]
    })?;

    let pos_scale = head_w_dip / glow_w_dip;
    let [gp0, gp1, gp2, gp3] = s.gradient_positions;
    let glow_positions = [
        gp0 * pos_scale,
        gp1 * pos_scale,
        gp2 * pos_scale,
        gp3 * pos_scale,
        1.0,
    ];
    let glow_alphas = [
        s.glow_opacity[0],
        s.glow_opacity[1],
        s.glow_opacity[2],
        s.glow_opacity[3],
        0.0,
    ];
    let glow = make_bgra_image(glow_w, glow_h, |x, y| {
        let tx = sweep_x(x, glow_w);
        let ty = 1.0 - (y as f32 + 0.5) / glow_h as f32;
        let ax = sample_stops(&glow_positions, &glow_alphas, tx);
        let ay = sample_stops(&s.glow_mask_positions, &s.glow_mask_opacity, ty);
        let alpha = ax * ay;
        [
            primary.b(),
            primary.g(),
            primary.r(),
            (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
        ]
    })?;

    let spark = make_bgra_image(spark_d, spark_d, |x, y| {
        let nx = ((x as f32 + 0.5) / spark_d as f32) * 2.0 - 1.0;
        let ny = ((y as f32 + 0.5) / spark_d as f32) * 2.0 - 1.0;
        let dist = (nx * nx + ny * ny).sqrt().clamp(0.0, 1.0);
        let alpha = sample_stops(&s.spark_positions, &s.spark_opacity, dist);
        [
            shine.b(),
            shine.g(),
            shine.r(),
            (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
        ]
    })?;

    let shimmer_w = 128_u32;
    let shimmer = make_bgra_image(shimmer_w, 1, |x, _| {
        let t = sweep_x(x, shimmer_w);
        let alpha = sample_stops(
            &LOADING_PROGRESS.wave_gradient_positions,
            &LOADING_PROGRESS.wave_gradient_opacity,
            t,
        );
        [
            foreground.b(),
            foreground.g(),
            foreground.r(),
            (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
        ]
    })?;

    Some(CachedStreakSprites {
        key,
        head,
        glow,
        spark,
        shimmer,
    })
}
