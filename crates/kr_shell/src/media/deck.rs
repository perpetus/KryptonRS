use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, Entity, IntoElement, Pixels, Render, Role,
    Subscription, Task, WeakEntity, Window, WindowHandle, canvas, div, px, size,
};
use kr_core::{
    core::ids::MediaId,
    model::{layout::TabLayout, media::MediaFlag},
    presentation::library::media::{MediaCard, media_cards},
};
use kr_i18n::t;
use kr_ui::{ActiveTheme as _, IconRole, IconView, tokens::library::MEDIA_CONTROLS};

use crate::{
    ShellSession,
    downloads::{colors, open_dropdown},
    session::DirtySignal,
};

use super::card::MediaCardView;

const MAX_CARDS: usize = kr_core::metrics::library::MAX_MEDIA_CARDS;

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

    fn reconcile(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let model = session.read(cx);
        let store = model.store();
        let layout = model.layout();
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
                let _closed = popup.update(cx, |_, window, _| window.remove_window());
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
        if self.sidebar_expanded == hover {
            return;
        }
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
    pub(super) fn scrub_changed(&mut self, active: bool, cx: &Context<Self>) {
        if self.scrubbing == active {
            return;
        }
        self.scrubbing = active;
        if active {
            self.close = None;
        } else if self.popup.is_some() {
            self.schedule_close(cx);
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
        explicit: bool,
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
        self.popup_keep |= explicit;
        if self.popup.is_some() || self.popup_opening {
            return;
        }
        self.popup_opening = true;
        let weak = cx.weak_entity();
        let extent = Self::popup_extent(model);
        let pending = open_dropdown(parent, anchor, extent, cx, move |_, cx| {
            cx.new(|_| MediaPopup { deck: weak })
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
                        let _closed = popup.update(cx, |_, window, _| window.remove_window());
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

    fn popup_extent(model: &ShellSession) -> gpui::Size<Pixels> {
        let t = MEDIA_CONTROLS;
        let store = model.store();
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
            });
        size(t.dropdown_width, height)
    }

    fn render_cards(&self, expanded: bool, horizontal: bool, cx: &App) -> Vec<MediaCardView> {
        let Some(session) = self.session.upgrade() else {
            return Vec::new();
        };
        let model = session.read(cx);
        let store = model.store();
        let palette = colors(model, cx);
        media_cards(store.library(), store.tabs(), horizontal)
            .map(|card| {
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
            })
            .collect()
    }
}

fn card_height() -> Pixels {
    let t = MEDIA_CONTROLS;
    t.button_size + 2.0 * (t.card_padding_block + px(1.0))
}

impl Render for MediaDeck {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let visible = self.session.upgrade().is_some_and(|session| {
            let model = session.read(cx);
            model.layout().tabs == TabLayout::Vertical
                && !model.layout().sidebar_icon_only
                && !model.download_shelf().read(cx).sidebar_open()
        });
        let count = self.count;
        let expanded = self.sidebar_expanded;
        let cards = self.render_cards(expanded, false, cx);
        let t = MEDIA_CONTROLS;
        #[expect(
            clippy::cast_precision_loss,
            reason = "the stack contains at most three media cards"
        )]
        let reserved = card_height() + t.peek * count.saturating_sub(1).min(t.max_peek) as f32;
        div()
            .relative()
            .w_full()
            .flex_none()
            .when(visible && count > 0, |el| {
                el.h(reserved).child(
                    div()
                        .id("sidebar-media-stack")
                        .absolute()
                        .bottom_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(t.stack_gap)
                        .on_hover(
                            cx.listener(|deck, hovering, _, cx| deck.sidebar_hover(*hovering, cx)),
                        )
                        .map(|el| {
                            if expanded {
                                el.children(cards.into_iter().rev())
                            } else {
                                el.children(cards.into_iter().enumerate().rev().map(
                                    |(level, card)| {
                                        #[expect(
                                            clippy::cast_precision_loss,
                                            reason = "the stack contains at most three media cards"
                                        )]
                                        let level = level.min(t.max_peek) as f32;
                                        let inset = gpui::relative(t.peek_scale * level / 2.0);
                                        div()
                                            .absolute()
                                            .bottom(t.peek * level)
                                            .left(inset)
                                            .right(inset)
                                            .opacity(1.0 - t.peek_opacity * level)
                                            .child(card)
                                    },
                                ))
                            }
                        }),
                )
            })
    }
}

struct MediaPopup {
    deck: WeakEntity<MediaDeck>,
}

impl Render for MediaPopup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let cards = self
            .deck
            .upgrade()
            .map_or_else(Vec::new, |deck| deck.read(cx).render_cards(true, true, cx));
        let deck = self.deck.clone();
        div()
            .id("media-dropdown")
            .role(Role::Group)
            .aria_label(t!("library-media"))
            .size_full()
            .bg(theme.palette.overlay)
            .rounded(theme.resolve_radius(theme.radii.button))
            .flex()
            .flex_col()
            .gap(MEDIA_CONTROLS.stack_gap)
            .overflow_y_scroll()
            .on_hover(move |hovered, _, cx| {
                if let Some(deck) = deck.upgrade() {
                    deck.update(cx, |deck, cx| deck.panel_hover(*hovered, cx));
                }
            })
            .children(cards.into_iter().rev())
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
    Some(
        div()
            .id("toolbar-media")
            .role(Role::Button)
            .aria_label(t!("library-media"))
            .relative()
            .flex_none()
            .size(theme.spacing.button_size)
            .mx(theme.spacing.button_margin)
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme.resolve_radius(theme.radii.button))
            .hover(|el| el.bg(theme.palette.button_hover))
            .on_hover(move |hovered, window, cx| {
                let parent = window.window_handle();
                let anchor = hover_anchor.get();
                deck.update(cx, |deck, cx| {
                    deck.button_hover = *hovered;
                    if *hovered {
                        deck.show_popup(parent, anchor, false, cx);
                    }
                    deck.schedule_close(cx);
                });
            })
            .on_click(move |_, window, cx| {
                let parent = window.window_handle();
                let anchor = click_anchor.get();
                click_deck.update(cx, |deck, cx| {
                    if deck.popup_keep && deck.popup.is_some() {
                        deck.close_popup(cx);
                    } else {
                        deck.show_popup(parent, anchor, true, cx);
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
