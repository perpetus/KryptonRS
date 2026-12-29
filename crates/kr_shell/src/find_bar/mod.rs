//! The bar that searches the page: a small window over the page's upper corner
//! that stays open while the user works in the page.

mod keys;
mod view;

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, Bounds, Context, Entity, Subscription, WeakEntity, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, size,
};
use kr_core::{
    core::geometry::Rect,
    model::{
        find_bar::{FindAction, FindBarMetrics},
        window::WindowFlag,
    },
};
use kr_ui::tokens::find_bar as tokens;

use crate::{
    DirtySignal, ShellHost, ShellSession,
    workspace::popup::{FlyoutAfterOpenHook, FlyoutGeometry, FlyoutWindowController},
};
use view::FindBarView;

/// Where the bar is, in the browser window.
#[derive(Clone, Copy, PartialEq)]
struct Shown {
    card: Rect,
    scale: f32,
}

/// The window that is about to open.
#[derive(Clone, Copy)]
struct Opening {
    shown: Shown,
    focus: bool,
}

pub(crate) struct FindBarHost {
    session: WeakEntity<ShellSession>,
    host: Rc<dyn ShellHost>,
    popup: FlyoutWindowController,
    view: Entity<FindBarView>,
    shown: Option<Shown>,
    opening: Option<Opening>,
    /// The browser's last request for the keyboard, and whether it still waits
    /// for the window.
    focus_serial: u64,
    wants_focus: bool,
    _signal: Subscription,
}

fn metrics() -> FindBarMetrics {
    FindBarMetrics {
        width: tokens::WIDTH.as_f32(),
        height: tokens::HEIGHT.as_f32(),
        margin: tokens::MARGIN.as_f32(),
        match_gap: tokens::MATCH_GAP.as_f32(),
    }
}

impl FindBarHost {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        host: Rc<dyn ShellHost>,
        signal: &Entity<DirtySignal>,
        cx: &mut Context<Self>,
    ) -> Self {
        let weak = cx.weak_entity();
        let popup = FlyoutWindowController::new(session.clone(), Rc::clone(&host)).with_failure(
            Rc::new(move |cx| drop(weak.update(cx, |host, cx| host.give_up(cx)))),
        );
        let view = cx.new(|cx| FindBarView::new(session.clone(), cx));
        let subscription = cx.observe(signal, |host, _, cx| host.sync(cx));
        Self {
            session,
            host,
            popup,
            view,
            shown: None,
            opening: None,
            focus_serial: 0,
            wants_focus: false,
            _signal: subscription,
        }
    }

    pub(crate) fn destroy(&mut self, cx: &mut App) {
        self.shown = None;
        self.opening = None;
        self.popup.destroy(cx);
    }

    /// The browser shows its own bar when a window can't open here.
    fn give_up(&mut self, cx: &mut App) {
        self.opening = None;
        if self.shown.take().is_some() {
            act(&self.session, FindAction::Unavailable, cx);
        }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let Some(entity) = self.session.upgrade() else {
            return;
        };
        let session = entity.read(cx);
        let window = session.window_state();
        let (client, scale) = (window.client, window.scale_factor);
        let active = window.flags.has(WindowFlag::Active);
        let rtl = session.store().window().right_to_left;
        let bar = session
            .store()
            .find_bar()
            .open()
            .filter(|bar| session.presented() && !client.is_empty() && !bar.area.is_empty())
            .cloned();
        let Some(bar) = bar else {
            self.hide(cx);
            return;
        };
        let shown = Shown {
            card: bar.placed(&metrics(), rtl),
            scale,
        };
        if bar.focus_serial != self.focus_serial {
            self.focus_serial = bar.focus_serial;
            // A search in a window behind others doesn't bring it to the front.
            self.wants_focus |= active || self.view.read(cx).has_keyboard();
        }
        self.view.update(cx, |view, cx| {
            view.set_bar(bar, shown.card.width, rtl, cx);
        });
        let moved = self.shown.replace(shown) != Some(shown);
        if self.popup.is_shown() {
            self.focus_open_bar(cx);
            if moved {
                self.request_place(cx);
            }
        } else if moved || self.wants_focus {
            self.request_place(cx);
        }
    }

    fn hide(&mut self, cx: &mut Context<Self>) {
        self.opening = None;
        self.wants_focus = false;
        if self.shown.take().is_some() {
            self.popup.hide(cx);
            self.view.update(cx, FindBarView::released);
        }
    }

    fn focus_open_bar(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.wants_focus) {
            self.view.update(cx, FindBarView::request_focus);
        }
    }

    fn request_place(&self, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        self.host.with_popup_anchor(
            Box::new(move |parent, cx| {
                drop(weak.update(cx, |host, cx| host.place(parent, cx)));
            }),
            cx,
        );
    }

    /// Opens the bar's window, or moves the open one.
    fn place(&mut self, parent: AnyWindowHandle, cx: &mut Context<Self>) {
        let (Some(shown), Some(entity)) = (self.shown, self.session.upgrade()) else {
            return;
        };
        let session = entity.read(cx);
        let client = session.window_state().client;
        let rtl = session.store().window().right_to_left;
        let fallback =
            session.parent_offset_in_frame(parent.window_id(), &session.layout(), client);
        let origin = self
            .host
            .popup_parent_origin(parent, cx)
            .unwrap_or(fallback);
        let card = shown.card;
        let anchor = Bounds::new(
            point(px(card.x - origin.0), px(card.y - origin.1)),
            size(px(card.width), px(card.height)),
        );
        if self.popup.is_shown() {
            self.popup.resize_card_to(Some(card.width), card.height, cx);
            self.popup.move_to(parent, anchor, cx);
            self.focus_open_bar(cx);
            return;
        }
        let mut focus = std::mem::take(&mut self.wants_focus);
        if let Some(opening) = self.opening.filter(|_| self.popup.is_open()) {
            if opening.shown == shown && !focus {
                return;
            }
            focus |= opening.focus;
        }
        self.opening = Some(Opening { shown, focus });
        let geometry = parent.update(cx, |_, window, cx| {
            FlyoutGeometry::card(card.width, card.height, window, cx)
        });
        let geometry = match geometry {
            Ok(geometry) => geometry,
            Err(error) => {
                log::warn!("find: the window for the bar is gone: {error:#}");
                self.give_up(cx);
                return;
            }
        };
        let insets = geometry.shadow_insets;
        let placement = PopupOptions {
            parent,
            anchor_rect: anchor,
            anchor: PopupAnchor::TopLeft,
            gravity: PopupGravity::BottomRight,
            constraint_adjustment: PopupConstraintAdjustment::empty(),
            offset: point(-insets.left_dip(), -insets.top_dip()),
            grab: true,
        };
        let view = self.view.clone();
        let session = self.session.clone();
        self.popup.set_passive(!focus);
        self.popup.open_placed(
            placement,
            rtl,
            geometry,
            Rc::new(move |_, _| view.clone().into_any_element()),
            Rc::new(move |cx| act(&session, FindAction::Close, cx)),
            Some(self.after_open(focus)),
            None,
            cx,
        );
    }

    fn after_open(&self, focus: bool) -> FlyoutAfterOpenHook {
        let session = self.session.clone();
        let view = self.view.downgrade();
        Rc::new(move |popup, window, cx| {
            crate::settings::dropdown::install(window, session.clone(), cx);
            popup.set_text_input_active(true);
            popup.stay_open();
            let session = session.clone();
            popup.set_on_escape(Some(Rc::new(move |cx| {
                act(&session, FindAction::Close, cx);
            })));
            drop(view.update(cx, |view, cx| view.opened(focus, window, cx)));
        })
    }
}

/// Sends what the user did, once the current update has ended.
fn act(session: &WeakEntity<ShellSession>, action: FindAction, cx: &mut App) {
    let session = session.clone();
    cx.defer(move |cx| {
        drop(session.update(cx, |session, cx| session.act_on_find(action, cx)));
    });
}
