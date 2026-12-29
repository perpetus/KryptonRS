use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, Entity, FocusHandle, IntoElement, Pixels,
    Render, Role, Subscription, SubtreeTransform, Task, WeakEntity, Window, WindowHandle, canvas,
    div, point, px, size,
};
use kr_core::{
    core::ids::MediaId,
    layout::shell_layout::ShellLayout,
    model::{layout::TabLayout, media::MediaFlag},
    presentation::library::media::{MediaCard, media_cards},
};
use kr_i18n::t;
use kr_ui::popup_card::{DropdownFrame, open_dropdown, render_dropdown};
use kr_ui::{
    ActiveTheme as _, HoverFill, IconRole, IconView,
    tokens::{library::MEDIA_CONTROLS, motion::CubicBezier},
};

use crate::{
    ShellSession,
    chrome::{
        dropdown::{attach_dropdown_backdrop, content_limit, menu_material},
        popup_backdrop::PopupBackdropHandle,
    },
    downloads::colors,
    session::DirtySignal,
};

use super::{card::MediaCardView, motion::DeckExits};

const MAX_CARDS: usize = kr_core::metrics::library::MAX_MEDIA_CARDS;
pub(super) const STACK_EASE: CubicBezier = CubicBezier::new(0.25, 1.0, 0.5, 1.0);

#[derive(Clone, Copy)]
struct StackMotion {
    started: Instant,
    moving_for: Duration,
    fading_for: Duration,
    from: (f32, f32),
}

impl StackMotion {
    fn sample(self, expanded: bool) -> (f32, f32) {
        let elapsed = self.started.elapsed().as_secs_f32();
        let target = if expanded { 0.0 } else { 1.0 };
        let blend = |start: f32, duration: Duration| {
            let fraction = STACK_EASE.evaluate((elapsed / duration.as_secs_f32()).min(1.0));
            start + (target - start) * fraction
        };
        (
            blend(self.from.0, self.moving_for),
            blend(self.from.1, self.fading_for),
        )
    }

    fn running(self) -> bool {
        self.started.elapsed() < self.moving_for.max(self.fading_for)
    }
}

#[derive(Clone, Copy)]
struct Sample {
    id: MediaId,
    position: f64,
    rate: f64,
    playing: bool,
    stamp: Instant,
}

impl Sample {
    fn from_card(card: MediaCard<'_>, stamp: Instant) -> Self {
        Self {
            id: card.value.id,
            position: card.value.position,
            rate: card.value.playback_rate,
            playing: card.value.flags.has(MediaFlag::Playing),
            stamp,
        }
    }

    fn position(self, now: Instant, duration: f64) -> f64 {
        let elapsed = if self.playing {
            now.saturating_duration_since(self.stamp).as_secs_f64()
        } else {
            0.0
        };
        (self.position + elapsed * self.rate).clamp(0.0, duration)
    }

    fn matches_report(self, report: Self) -> bool {
        self.id == report.id
            && self.position.to_bits() == report.position.to_bits()
            && self.rate.to_bits() == report.rate.to_bits()
            && self.playing == report.playing
    }
}

pub(crate) struct MediaDeck {
    session: WeakEntity<ShellSession>,
    samples: [Option<Sample>; MAX_CARDS],
    count: usize,
    button_hover: bool,
    panel_hover: bool,
    sidebar_expanded: bool,
    sidebar_hovered: bool,
    toolbar_focus: FocusHandle,
    stack_motion: Option<StackMotion>,
    entrance: Option<(Instant, Duration)>,
    exits: DeckExits,
    was_obscured: bool,
    popup_opening: bool,
    popup_keep: bool,
    scrubbing: bool,
    popup: Option<WindowHandle<MediaPopup>>,
    clock: Option<Task<()>>,
    close: Option<Task<()>>,
    now: Instant,
    _update: Subscription,
}

impl MediaDeck {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        signal: &Entity<DirtySignal>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            session,
            samples: [None; MAX_CARDS],
            count: 0,
            button_hover: false,
            panel_hover: false,
            sidebar_expanded: false,
            sidebar_hovered: false,
            toolbar_focus: cx.focus_handle(),
            stack_motion: None,
            entrance: None,
            exits: DeckExits::default(),
            was_obscured: false,
            popup_opening: false,
            popup_keep: false,
            scrubbing: false,
            popup: None,
            clock: None,
            close: None,
            now: Instant::now(),
            _update: cx.observe(signal, |deck, _, cx| deck.reconcile(cx)),
        }
    }

    pub(crate) fn sidebar_reserved_height(&self, layout: &ShellLayout) -> Pixels {
        if self.count == 0 || layout.tabs != TabLayout::Vertical || layout.sidebar_icon_only {
            return Pixels::ZERO;
        }
        let levels = self.count.saturating_sub(1).min(MEDIA_CONTROLS.max_peek);
        card_height() + MEDIA_CONTROLS.peek * f32::from(u8::try_from(levels).unwrap_or_default())
    }

    fn reconcile(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let model = session.read(cx);
        let store = model.store();
        let layout = model.sidebar_layout();
        let horizontal = layout.tabs != TabLayout::Vertical;
        let presented = model.presented();
        let now = Instant::now();
        let mut samples = [None; MAX_CARDS];
        let mut count = 0;
        for (slot, card) in
            samples
                .iter_mut()
                .zip(media_cards(store.library(), store.tabs(), horizontal))
        {
            let report = Sample::from_card(card, now);
            *slot = Some(
                self.samples
                    .iter()
                    .flatten()
                    .copied()
                    .find(|sample| sample.matches_report(report))
                    .unwrap_or(report),
            );
            count += 1;
        }
        let entering = self.count == 0 && count > 0;
        let vertical_chrome = presented
            && !horizontal
            && !layout.sidebar_icon_only
            && (layout.sidebar_visible || layout.sidebar_overlays);
        let theme = cx.theme();
        if !vertical_chrome || count == 0 || !theme.animations_enabled(cx) {
            self.entrance = None;
        } else if entering {
            let duration = theme.duration(MEDIA_CONTROLS.reveal_ms);
            self.entrance = (!duration.is_zero()).then_some((now, duration));
        }
        self.exits.reconcile(
            |id| samples.iter().flatten().any(|sample| sample.id == id),
            vertical_chrome && theme.animations_enabled(cx),
            self.was_obscured,
            theme,
            now,
        );
        self.samples = samples;
        self.count = count;
        if !presented
            || count == 0
            || !horizontal
            || store.library().open
            || store.command_bar().open
            || !layout.toolbar_visible
        {
            self.close_popup(cx);
        }
        if layout.sidebar_icon_only || horizontal || !presented {
            self.sidebar_expanded = false;
            self.stack_motion = None;
        }
        self.now = now;
        self.clock(cx);
        self.refresh(cx);
    }

    fn refresh(&self, cx: &mut Context<Self>) {
        if let Some(popup) = self.popup {
            cx.defer(move |cx| {
                let _refreshed = popup.update(cx, |_, _, cx| cx.notify());
            });
        }
        cx.notify();
    }

    fn close_popup(&mut self, cx: &mut Context<Self>) {
        self.popup_keep = false;
        self.panel_hover = false;
        self.scrubbing = false;
        self.close = None;
        if let Some(popup) = self.popup.take() {
            cx.defer(move |cx| {
                let _closed = popup.update(cx, |_, window, _| {
                    window.hide_anchored_popup();
                    window.remove_window();
                });
            });
        }
        self.clock(cx);
    }

    fn clock(&mut self, cx: &Context<Self>) {
        let visible = self.sidebar_expanded || self.popup.is_some();
        if !visible || !self.samples.iter().flatten().any(|sample| sample.playing) {
            self.clock = None;
            return;
        }
        if self.clock.is_some() {
            return;
        }
        self.clock = Some(cx.spawn(async |deck, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let updated = deck.update(cx, |deck, cx| {
                    deck.now = Instant::now();
                    deck.refresh(cx);
                });
                if updated.is_err() {
                    break;
                }
            }
        }));
    }

    fn sidebar_hover(&mut self, hover: bool, cx: &mut Context<Self>) {
        self.sidebar_hovered = hover;
        if self.sidebar_expanded == hover || (!hover && self.scrubbing) {
            return;
        }
        let motion = if cx.theme().animations_enabled(cx) {
            let theme = cx.theme();
            let rest = if self.sidebar_expanded { 0.0 } else { 1.0 };
            let from = self
                .stack_motion
                .map_or((rest, rest), |motion| motion.sample(self.sidebar_expanded));
            Some(StackMotion {
                started: Instant::now(),
                moving_for: theme.duration(MEDIA_CONTROLS.stack_ms),
                fading_for: theme.duration(MEDIA_CONTROLS.reveal_ms),
                from,
            })
        } else {
            None
        };
        self.stack_motion = motion;
        self.sidebar_expanded = hover;
        self.now = Instant::now();
        self.clock(cx);
        cx.notify();
    }

    fn panel_hover(&mut self, hover: bool, cx: &Context<Self>) {
        self.panel_hover = hover;
        self.schedule_close(cx);
    }

    /// A seek drag holds the dropdown open; its end schedules the close
    /// (`media_stack.cpp:237, 568-569`).
    pub(super) fn scrub_changed(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.scrubbing == active {
            return;
        }
        self.scrubbing = active;
        if active {
            self.close = None;
        } else if self.popup.is_some() {
            self.schedule_close(cx);
        } else if !self.sidebar_hovered {
            self.sidebar_hover(false, cx);
        }
    }

    fn schedule_close(&mut self, cx: &Context<Self>) {
        if self.button_hover || self.panel_hover || self.popup_keep || self.scrubbing {
            self.close = None;
            return;
        }
        if self.close.is_some() {
            return;
        }
        self.close = Some(cx.spawn(async |deck, cx| {
            cx.background_executor()
                .timer(Duration::from_secs_f32(
                    MEDIA_CONTROLS.hover_close_delay_ms / 1000.0,
                ))
                .await;
            let _closed = deck.update(cx, |deck, cx| {
                deck.close = None;
                if !deck.button_hover && !deck.panel_hover && !deck.popup_keep && !deck.scrubbing {
                    deck.close_popup(cx);
                    cx.notify();
                }
            });
        }));
    }

    fn show_popup(
        &mut self,
        parent: AnyWindowHandle,
        anchor: Bounds<Pixels>,
        scale: f32,
        keyboard: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let model = session.read(cx);
        let store = model.store();
        if !model.presented()
            || self.count == 0
            || model.menu().is_some()
            || store.library().open
            || store.command_bar().open
            || !model.layout().toolbar_visible
        {
            return;
        }
        let frame = DropdownFrame::new(Self::popup_extent(model, cx), scale, cx);
        if self.popup_opening || (self.popup.is_some() && (!keyboard || self.popup_keep)) {
            return;
        }
        if self.popup.is_some() {
            self.close_popup(cx);
        }
        self.popup_keep = keyboard;
        self.popup_opening = true;
        let weak = cx.weak_entity();
        let popup_session = self.session.clone();
        let pending = open_dropdown(parent, anchor, frame, keyboard, cx, move |window, cx| {
            let material = popup_session
                .upgrade()
                .map(|session| menu_material(session.read(cx)));
            let backdrop =
                material.and_then(|material| attach_dropdown_backdrop(window, frame, material, cx));
            cx.new(|cx| {
                let focus = cx.focus_handle();
                let activation = keyboard.then(|| {
                    cx.observe_window_activation(window, |this: &mut MediaPopup, window, cx| {
                        if window.is_window_active() {
                            this.was_active = true;
                        } else if this.was_active {
                            this.dismiss(cx);
                        }
                    })
                });
                if keyboard {
                    focus.focus(window, cx);
                    window.on_next_frame(Window::focus_next);
                }
                MediaPopup {
                    deck: weak,
                    focus,
                    was_active: false,
                    frame,
                    backdrop,
                    _activation: activation,
                }
            })
        });
        cx.spawn(async move |deck, cx| {
            let result = pending.await;
            let _registered = deck.update(cx, |deck, cx| {
                deck.popup_opening = false;
                match result {
                    Ok(popup) if deck.button_hover || deck.popup_keep => {
                        deck.popup = Some(popup);
                        deck.now = Instant::now();
                        deck.clock(cx);
                    }
                    Ok(popup) => {
                        let _closed = popup.update(cx, |_, window, _| {
                            window.hide_anchored_popup();
                            window.remove_window();
                        });
                    }
                    Err(error) => {
                        log::warn!("media: unable to open the playback dropdown: {error}");
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The stack's content extent: the dropdown width and the expanded cards
    /// with `stack_gap` between them, both inside the popup viewport (the
    /// rest scrolls, as `MediaStack::Render` caps the scroll viewer).
    fn popup_extent(model: &ShellSession, cx: &App) -> gpui::Size<Pixels> {
        let t = MEDIA_CONTROLS;
        let store = model.store();
        let limit = content_limit(model.window_state().client, cx);
        let height =
            media_cards(store.library(), store.tabs(), true).fold(px(0.0), |height, card| {
                height
                    + card_height()
                    + t.info_max_height
                    + if card.position_visible {
                        t.progress_row_height
                    } else {
                        px(0.0)
                    }
                    + t.stack_gap
            }) - t.stack_gap;
        size(
            t.dropdown_width.min(limit.width),
            height.max(px(0.0)).min(limit.height),
        )
    }

    fn render_cards(
        &self,
        expanded: bool,
        horizontal: bool,
        reveal: f32,
        cx: &App,
    ) -> Vec<MediaCardView> {
        let Some(session) = self.session.upgrade() else {
            return Vec::new();
        };
        let model = session.read(cx);
        let store = model.store();
        let palette = colors(model, cx);
        let notes_visible = model.presented()
            && store
                .window()
                .window
                .flags
                .has(kr_core::model::window::WindowFlag::Active)
            && !store.library().open
            && !store.command_bar().open;
        media_cards(store.library(), store.tabs(), horizontal)
            .enumerate()
            .map(|(index, card)| {
                let value = card.value;
                let position = self
                    .samples
                    .iter()
                    .flatten()
                    .find(|sample| sample.id == value.id)
                    .map_or(value.position, |sample| {
                        sample.position(self.now, value.duration)
                    });
                MediaCardView::new(
                    card,
                    model,
                    self.session.clone(),
                    position,
                    expanded,
                    palette,
                )
                .motion(reveal, notes_visible && index == 0)
            })
            .collect()
    }
}

fn card_height() -> Pixels {
    let t = MEDIA_CONTROLS;
    t.button_size + 2.0 * (t.card_padding_block + px(1.0))
}

impl Render for MediaDeck {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(session) = self.session.upgrade() else {
            return div().into_any_element();
        };
        let model = session.read(cx);
        let layout = model.sidebar_layout();
        let reserved = self.sidebar_reserved_height(&layout);
        let mounted = model.presented()
            && (layout.sidebar_visible || layout.sidebar_overlays)
            && layout.tabs == TabLayout::Vertical
            && !layout.sidebar_icon_only;
        let obscured = model.download_shelf().read(cx).sidebar_open();
        let visible = mounted && reserved > Pixels::ZERO && !obscured;
        let now = Instant::now();
        let animate = mounted && cx.theme().animations_enabled(cx);
        if obscured && !self.was_obscured {
            self.exits
                .reconcile(|_| false, animate, true, cx.theme(), now);
            self.sidebar_expanded = false;
            self.stack_motion = None;
        } else if !obscured && self.was_obscured {
            self.exits.finish();
            let duration = cx.theme().duration(MEDIA_CONTROLS.reveal_ms);
            self.entrance = (animate && visible).then_some((now, duration));
        }
        self.was_obscured = obscured;
        if !animate {
            self.exits.finish();
        }
        if self.exits.advance(now, window) {
            window.request_animation_frame();
        }
        let entrance = if visible && cx.theme().animations_enabled(cx) {
            self.entrance.and_then(|(started, duration)| {
                let elapsed = started.elapsed();
                (elapsed < duration).then(|| elapsed.as_secs_f32() / duration.as_secs_f32())
            })
        } else {
            None
        };
        if entrance.is_some() {
            window.request_animation_frame();
        } else {
            self.entrance = None;
        }
        let entrance_blur = MEDIA_CONTROLS.enter_blur
            * entrance.map_or(0.0, |fraction| 1.0 - STACK_EASE.evaluate(fraction));
        let expanded = self.sidebar_expanded;
        let animating = self
            .stack_motion
            .filter(|motion| visible && cx.theme().animations_enabled(cx) && motion.running());
        let rest = if expanded { 0.0 } else { 1.0 };
        let (shift, fade) = animating.map_or((rest, rest), |motion| motion.sample(expanded));
        if animating.is_some() {
            window.request_animation_frame();
        }
        let row_reveal = if expanded {
            animating.map_or(1.0, |motion| {
                STACK_EASE.evaluate(
                    (motion.started.elapsed().as_secs_f32() / motion.fading_for.as_secs_f32())
                        .min(1.0),
                )
            })
        } else {
            1.0
        };
        let cards = self.render_cards(expanded, false, row_reveal, cx);
        let t = MEDIA_CONTROLS;
        let stack =
            div()
                .relative()
                .w_full()
                .flex_none()
                .when(mounted, |el| el.h(reserved))
                .child(self.exits.capture_viewport())
                .children(self.exits.render(now))
                .when(visible, |el| {
                    el.when(!expanded && animating.is_some(), |el| {
                        el.child(
                            div()
                                .id("collapsed-media-transition-hover")
                                .absolute()
                                .inset_0()
                                .on_hover(cx.listener(|deck, hovering, _, cx| {
                                    if *hovering {
                                        deck.sidebar_hover(true, cx);
                                    }
                                })),
                        )
                    })
                    .child(
                        div()
                            .id("sidebar-media-stack")
                            .absolute()
                            .bottom_0()
                            .w_full()
                            .flex()
                            .flex_col()
                            .gap(t.stack_gap)
                            .when(!expanded && animating.is_none(), |el| el.h(reserved))
                            .when(expanded || animating.is_none(), |el| {
                                el.on_hover(cx.listener(|deck, hovering, _, cx| {
                                    deck.sidebar_hover(*hovering, cx);
                                }))
                            })
                            .map(|el| {
                                if expanded || animating.is_some() {
                                    el.children(cards.into_iter().enumerate().rev().map(
                                    |(slot, card)| {
                                        #[expect(
                                            clippy::cast_precision_loss,
                                            reason = "the stack contains at most three media cards"
                                        )]
                                        let level = slot.min(t.max_peek) as f32;
                                        let offset = ((card_height() + t.stack_gap) * level
                                            - t.peek * level)
                                            * shift;
                                        div().w_full().child(gpui::transformed(
                                            card,
                                            SubtreeTransform {
                                                offset: point(Pixels::ZERO, offset),
                                                scale: 1.0 - t.peek_scale * level * shift,
                                                origin: point(0.5, 0.0),
                                                opacity: 1.0 - t.peek_opacity * level * fade,
                                                ..SubtreeTransform::default()
                                            },
                                        ).gaussian_blur(entrance_blur))
                                    },
                                ))
                                } else {
                                    el.children(cards.into_iter().enumerate().rev().map(
                                    |(slot, card)| {
                                        #[expect(
                                            clippy::cast_precision_loss,
                                            reason = "the stack contains at most three media cards"
                                        )]
                                        let level = slot.min(t.max_peek) as f32;
                                        div()
                                            .absolute()
                                            .bottom(t.peek * level)
                                            .w_full()
                                            .child(self.exits.capture(card, slot, SubtreeTransform {
                                                scale: 1.0 - t.peek_scale * level,
                                                origin: point(0.5, 0.0),
                                                opacity: 1.0 - t.peek_opacity * level,
                                                ..SubtreeTransform::default()
                                            }, entrance_blur))
                                    },
                                ))
                                }
                            }),
                    )
                });
        if let Some(entrance) = entrance {
            gpui::transformed(
                stack,
                SubtreeTransform {
                    offset: point(Pixels::ZERO, t.appear_offset * (1.0 - entrance)),
                    opacity: entrance,
                    ..SubtreeTransform::default()
                },
            )
            .into_any_element()
        } else {
            stack.into_any_element()
        }
    }
}

struct MediaPopup {
    deck: WeakEntity<MediaDeck>,
    focus: FocusHandle,
    was_active: bool,
    frame: DropdownFrame,
    backdrop: Option<Box<dyn PopupBackdropHandle>>,
    _activation: Option<Subscription>,
}

impl MediaPopup {
    fn dismiss(&self, cx: &mut Context<Self>) {
        if let Some(deck) = self.deck.upgrade() {
            deck.update(cx, |deck, cx| {
                deck.close_popup(cx);
                cx.notify();
            });
        }
    }
}

impl Render for MediaPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cards = self.deck.upgrade().map_or_else(Vec::new, |deck| {
            deck.read(cx).render_cards(true, true, 1.0, cx)
        });
        let deck = self.deck.clone();
        let stack = div()
            .id("media-dropdown")
            .role(Role::Group)
            .aria_label(t!("library-media"))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.dismiss(cx);
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .gap(MEDIA_CONTROLS.stack_gap)
            .overflow_y_scroll()
            .on_hover(move |hovered, _, cx| {
                if let Some(deck) = deck.upgrade() {
                    deck.update(cx, |deck, cx| deck.panel_hover(*hovered, cx));
                }
            })
            .children(cards.into_iter().rev());
        render_dropdown(
            self.frame,
            self.backdrop
                .as_deref()
                .is_some_and(|handle| handle.expects_backdrop(cx)),
            stack,
            window,
            cx,
        )
    }
}

pub(crate) fn toolbar_button(model: &ShellSession, cx: &App) -> Option<AnyElement> {
    let deck = model.media_deck();
    if deck.read(cx).count == 0 {
        return None;
    }
    let theme = cx.theme();
    let anchor = Rc::new(Cell::new(Bounds::default()));
    let hover_anchor = anchor.clone();
    let click_anchor = anchor.clone();
    let click_deck = deck.clone();
    let radius = theme.resolve_radius(theme.radii.button);
    Some(
        div()
            .id("toolbar-media")
            .role(Role::Button)
            .aria_label(t!("library-media"))
            .track_focus(&deck.read(cx).toolbar_focus)
            .tab_stop(true)
            .relative()
            .flex_none()
            .size(theme.spacing.button_size)
            .mx(theme.spacing.button_margin)
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius)
            .child(HoverFill::button(theme.palette.button_hover, radius))
            .on_hover(move |hovered, window, cx| {
                let parent = window.window_handle();
                let scale = window.scale_factor();
                let anchor = hover_anchor.get();
                deck.update(cx, |deck, cx| {
                    deck.button_hover = *hovered;
                    if *hovered {
                        deck.show_popup(parent, anchor, scale, false, cx);
                    }
                    deck.schedule_close(cx);
                });
            })
            .on_click(move |event, window, cx| {
                let parent = window.window_handle();
                let scale = window.scale_factor();
                let anchor = click_anchor.get();
                click_deck.update(cx, |deck, cx| {
                    if deck.popup_keep && deck.popup.is_some() {
                        deck.close_popup(cx);
                    } else {
                        deck.show_popup(parent, anchor, scale, event.is_keyboard(), cx);
                    }
                });
            })
            .child(
                canvas(move |bounds, _, _| anchor.set(bounds), |_, (), _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .child(IconView::new(IconRole::Play).size(theme.spacing.icon_size))
            .into_any_element(),
    )
}
