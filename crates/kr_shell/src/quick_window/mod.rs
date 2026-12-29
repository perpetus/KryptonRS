//! The quick window's introduction and download cards. Each card is its own
//! small passive popup, so the page around it keeps the pointer and the
//! keyboard (`quick_window_cards.cpp`).
//!
//! Nothing here takes focus, and the browser owns which notices exist: a close
//! button only asks it, and the card leaves when the browser drops the notice.

mod card;

use std::rc::Rc;

use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, AvailableSpace, Bounds, Context, Entity,
    IntoElement as _, Pixels, Size, Styled as _, Subscription, WeakEntity, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, size,
};
use kr_core::{
    core::geometry::Rect,
    model::window::WindowFlag,
    presentation::quick_window::{QuickDownloadGrid, place_quick_intro, quick_card_area},
};

use self::card::{CardContent, CardKind, CardLook, CardView, quick_window};
use crate::chrome::hidden_popups;
use crate::{DirtySignal, ShellHost, ShellSession};

/// One card's window, kept while its notice exists.
struct Popup {
    kind: CardKind,
    window: Option<WindowHandle<CardView>>,
    /// The place being opened or moved to.
    pending: Option<Rect>,
    shown: Option<Rect>,
    /// The place `shown` was measured in, dropped when its contents change.
    measured_in: Option<Rect>,
    /// Rejects an open that a later place, or a hide, overtook.
    serial: u64,
}

impl Popup {
    const fn new(kind: CardKind) -> Self {
        Self {
            kind,
            window: None,
            pending: None,
            shown: None,
            measured_in: None,
            serial: 0,
        }
    }
}

/// Opens, places and closes the cards.
pub(crate) struct QuickWindowCards {
    session: WeakEntity<ShellSession>,
    host: Rc<dyn ShellHost>,
    cards: Vec<Popup>,
    /// The introduction's measured height, which the download cards stay below.
    intro_height: f32,
    next_serial: u64,
    _observe: Subscription,
}

impl QuickWindowCards {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        host: Rc<dyn ShellHost>,
        signal: &Entity<DirtySignal>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            session,
            host,
            cards: Vec::new(),
            intro_height: 0.0,
            next_serial: 0,
            _observe: cx.observe(signal, |this, _, cx| this.sync(cx)),
        }
    }

    /// Lists the cards that belong on screen and where, or nothing.
    fn wanted(&self, session: &ShellSession) -> Vec<(CardKind, Rect)> {
        let flags = session.window_state().flags;
        let area = quick_card_area(&session.layout());
        if !session.presented()
            || flags.has(WindowFlag::Fullscreen)
            || flags.has(WindowFlag::TabFullscreen)
            || area.width <= 0.0
            || area.height <= 0.0
        {
            return Vec::new();
        }
        let Some(quick) = quick_window(session).filter(|quick| quick.info.notices_available) else {
            return Vec::new();
        };
        let mut wanted = Vec::with_capacity(quick.downloads.len() + 1);
        let intro_height = if quick.info.show_intro {
            wanted.push((CardKind::Intro, place_quick_intro(area, area.height)));
            self.intro_height
        } else {
            0.0
        };
        let grid = QuickDownloadGrid::new(area, intro_height);
        wanted.extend(
            grid.shown(quick.downloads)
                .iter()
                .enumerate()
                .map(|(index, download)| (CardKind::Download(download.id), grid.place(index))),
        );
        wanted
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let state = session.read(cx);
        let wanted = self.wanted(state);
        if wanted.is_empty() && self.cards.is_empty() {
            return;
        }
        // A hidden window keeps its cards for its return; a dropped notice
        // doesn't.
        let quick = quick_window(state);
        let listed = |kind| match (kind, &quick) {
            (_, None) => false,
            (CardKind::Intro, Some(quick)) => quick.info.show_intro,
            (CardKind::Download(id), Some(quick)) => {
                quick.downloads.iter().any(|download| download.id == id)
            }
        };
        let mut closing = Vec::new();
        let mut index = 0;
        while let Some(card) = self.cards.get(index) {
            let kind = card.kind;
            if wanted.iter().any(|(other, _)| *other == kind) {
                index += 1;
            } else if listed(kind) {
                closing.push((kind, None));
                index += 1;
            } else {
                closing.push((kind, Some(self.cards.remove(index))));
            }
        }
        let contents: Vec<_> = wanted
            .iter()
            .filter_map(|&(kind, _)| {
                let content = CardContent::read(kind, state)?;
                Some((kind, content, CardLook::read(kind, state, cx)))
            })
            .collect();

        let host = Rc::clone(&self.host);
        for (kind, removed) in closing {
            if let Some(mut card) = removed {
                hide(&mut card, &*host, cx);
                if let Some(window) = card.window {
                    remove_later(window, cx);
                }
            } else if let Some(card) = self.cards.iter_mut().find(|card| card.kind == kind) {
                hide(card, &*host, cx);
            }
        }
        for (kind, content, look) in contents {
            let Some(card) = self.cards.iter_mut().find(|card| card.kind == kind) else {
                continue;
            };
            let changed = card.window.is_some_and(|window| {
                window
                    .update(cx, |view, _, cx| view.update(content, look, cx))
                    .unwrap_or(true)
            });
            // Only the introduction's height follows its text.
            if changed && kind == CardKind::Intro {
                card.measured_in = None;
            }
        }
        for (kind, place) in wanted {
            self.place(kind, place, cx);
        }
    }

    /// Shows the card at `place`, unless it is there or on its way.
    fn place(&mut self, kind: CardKind, place: Rect, cx: &mut Context<Self>) {
        let card = if let Some(card) = self.cards.iter_mut().find(|card| card.kind == kind) {
            card
        } else {
            self.cards.push(Popup::new(kind));
            let Some(card) = self.cards.last_mut() else {
                return;
            };
            card
        };
        if card.pending == Some(place)
            || (card.pending.is_none() && card.shown.is_some() && card.measured_in == Some(place))
        {
            return;
        }
        self.next_serial = self.next_serial.wrapping_add(1);
        let serial = self.next_serial;
        card.serial = serial;
        card.pending = Some(place);
        let weak = cx.weak_entity();
        self.host.with_popup_anchor(
            Box::new(move |parent, cx| {
                drop(weak.update(cx, |this, cx| this.open(kind, serial, place, parent, cx)));
            }),
            cx,
        );
    }

    fn card(&mut self, kind: CardKind, serial: u64) -> Option<&mut Popup> {
        self.cards
            .iter_mut()
            .find(|card| card.kind == kind && card.serial == serial)
    }

    /// Whether `place` is still where the card belongs.
    fn is_wanted(&self, kind: CardKind, place: Rect, cx: &App) -> bool {
        self.session.upgrade().is_some_and(|session| {
            self.wanted(session.read(cx))
                .into_iter()
                .any(|wanted| wanted == (kind, place))
        })
    }

    fn open(
        &mut self,
        kind: CardKind,
        serial: u64,
        place: Rect,
        parent: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        if self.card(kind, serial).is_none() {
            return;
        }
        let session = self.session.upgrade();
        let content = session.as_ref().and_then(|session| {
            let session = session.read(cx);
            let content = CardContent::read(kind, session)?;
            Some((content, CardLook::read(kind, session, cx)))
        });
        let (Some(session), Some((content, look)), true) =
            (session, content, self.is_wanted(kind, place, cx))
        else {
            if let Some(card) = self.card(kind, serial) {
                card.pending = None;
            }
            return;
        };
        let state = session.read(cx);
        let client = state.window_state().client;
        let fallback = state.parent_offset_in_frame(parent.window_id(), &state.layout(), client);
        let origin = self
            .host
            .popup_parent_origin(parent, cx)
            .unwrap_or(fallback);
        if let Some(window) = self.card(kind, serial).and_then(|card| card.window) {
            if self.show(window, kind, serial, place, parent, origin, cx) {
                return;
            }
            if let Some(card) = self.card(kind, serial) {
                card.window = None;
                card.shown = None;
            }
            remove_later(window, cx);
        }

        let (placement, extent) = popup_options(kind, place, parent, origin);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.0), px(0.0)),
                extent,
            ))),
            titlebar: None,
            focus: false,
            show: false,
            kind: WindowKind::AnchoredPopup(placement),
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            topmost_direct_composition: true,
            ..WindowOptions::default()
        };
        let view_session = self.session.clone();
        let opened = cx.open_window(options, move |_, cx| {
            cx.new(|_| CardView::new(view_session, kind, content, look))
        });
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = opened.await;
            cx.update(|cx| {
                let window = match result {
                    Ok(window) => window,
                    Err(error) => {
                        log::warn!("quick window: unable to open a card: {error:#}");
                        let _cleared = this.update(cx, |this, _| {
                            if let Some(card) = this.card(kind, serial) {
                                card.pending = None;
                            }
                        });
                        return;
                    }
                };
                let kept = this.update(cx, |this, cx| {
                    if !this.is_wanted(kind, place, cx) {
                        if let Some(card) = this.card(kind, serial) {
                            card.pending = None;
                        }
                        return false;
                    }
                    let Some(card) = this.card(kind, serial) else {
                        return false;
                    };
                    card.window = Some(window);
                    if this.show(window, kind, serial, place, parent, origin, cx) {
                        return true;
                    }
                    if let Some(card) = this.card(kind, serial) {
                        card.window = None;
                        card.pending = None;
                    }
                    false
                });
                if kept.ok() != Some(true) {
                    remove_later(window, cx);
                }
            });
        })
        .detach();
    }

    /// Measures, places and shows an open card. False when its window is gone.
    #[expect(
        clippy::too_many_arguments,
        reason = "The card's identity and the anchor its window resolves against"
    )]
    fn show(
        &mut self,
        window: WindowHandle<CardView>,
        kind: CardKind,
        serial: u64,
        place: Rect,
        parent: AnyWindowHandle,
        origin: (f32, f32),
        cx: &mut Context<Self>,
    ) -> bool {
        let previous = self.card(kind, serial).and_then(|card| card.shown);
        let host = Rc::clone(&self.host);
        let content = self.session.upgrade().and_then(|session| {
            let session = session.read(cx);
            let content = CardContent::read(kind, session)?;
            Some((content, CardLook::read(kind, session, cx)))
        });
        let shown = window.update(cx, |view, window, cx| {
            if let Some((content, look)) = content {
                view.update(content, look, cx);
            }
            let frame = if kind == CardKind::Intro {
                let height = measure(view, px(place.width), window, cx);
                Rect {
                    height: height.min(place.height),
                    ..place
                }
            } else {
                place
            };
            if previous != Some(frame) {
                let (options, extent) = popup_options(kind, frame, parent, origin);
                host.configure_notification_popup(window, true);
                let margin = kind.margin();
                window.set_anchored_popup_hit_bounds(Some(Bounds::new(
                    point(margin, margin),
                    size(px(frame.width), px(frame.height)),
                )));
                hidden_popups::show(window, &options, extent, false, cx);
            }
            if previous.is_none() {
                host.notice_visibility_changed(window, true);
            }
            cx.notify();
            frame
        });
        let Ok(frame) = shown else {
            return false;
        };
        if let Some(card) = self.card(kind, serial) {
            card.pending = None;
            card.shown = Some(frame);
            card.measured_in = Some(place);
        }
        if kind == CardKind::Intro && self.intro_height.to_bits() != frame.height.to_bits() {
            self.intro_height = frame.height;
            // The downloads fit below it, now that its height is known.
            let weak = cx.weak_entity();
            cx.defer(move |cx| drop(weak.update(cx, Self::sync_downloads)));
        }
        true
    }

    /// Places the download cards again after the introduction's height changed.
    fn sync_downloads(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let wanted = self.wanted(session.read(cx));
        let host = Rc::clone(&self.host);
        for card in &mut self.cards {
            if !wanted.iter().any(|(kind, _)| *kind == card.kind) {
                hide(card, &*host, cx);
            }
        }
        for (kind, place) in wanted {
            if kind != CardKind::Intro {
                self.place(kind, place, cx);
            }
        }
    }

    pub(crate) fn destroy(&mut self, cx: &mut App) {
        for mut card in self.cards.drain(..) {
            hide(&mut card, &*self.host, cx);
            if let Some(window) = card.window {
                remove_later(window, cx);
            }
        }
    }
}

fn hide(card: &mut Popup, host: &dyn ShellHost, cx: &mut App) {
    card.serial = 0;
    card.pending = None;
    if card.shown.take().is_none() {
        return;
    }
    if let Some(window) = card.window {
        let hidden = window.update(cx, |_, window, cx| {
            hidden_popups::hide(window, cx);
            host.notice_visibility_changed(window, false);
        });
        if hidden.is_err() {
            card.window = None;
        }
    }
}

fn remove_later(window: WindowHandle<CardView>, cx: &mut App) {
    cx.defer(move |cx| {
        let _removed = window.update(cx, |_, window, _| window.remove_window());
    });
}

fn measure(view: &CardView, width: Pixels, window: &mut Window, cx: &mut Context<CardView>) -> f32 {
    let available = size(AvailableSpace::Definite(width), AvailableSpace::MinContent);
    let mut card = view.card(cx).w(width).into_any_element();
    let measured = window.measure_element(cx.entity_id(), &mut card, available, cx);
    f32::from(measured.height)
}

/// The popup window around a card at `place`, glow included.
fn popup_options(
    kind: CardKind,
    place: Rect,
    parent: AnyWindowHandle,
    origin: (f32, f32),
) -> (PopupOptions, Size<Pixels>) {
    let margin = kind.margin();
    let extent = size(
        px(place.width.max(1.0)) + margin * 2.0,
        px(place.height.max(1.0)) + margin * 2.0,
    );
    let options = PopupOptions {
        parent,
        anchor_rect: Bounds::new(
            point(
                px(place.x - origin.0) - margin,
                px(place.y - origin.1) - margin,
            ),
            extent,
        ),
        anchor: PopupAnchor::TopLeft,
        gravity: PopupGravity::BottomRight,
        constraint_adjustment: PopupConstraintAdjustment::empty(),
        offset: point(px(0.0), px(0.0)),
        grab: false,
    };
    (options, extent)
}
