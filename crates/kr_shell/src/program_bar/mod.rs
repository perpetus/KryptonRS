//! The bar over the lower edge of the page while a program outside of the
//! browser uses it. It names the program, stops it, and asks what the program
//! needs to know.
//!
//! It's a small window of its own that takes clicks and never the keyboard, so
//! the page under it goes on as before.

mod view;

use std::rc::Rc;

use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, AvailableSpace, Bounds, Context, Entity,
    IntoElement as _, Pixels, Size, Styled as _, Subscription, WeakEntity, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, size,
};
use kr_core::{
    core::{geometry::Rect, ids::AgentRecordId},
    model::window::WindowFlag,
};
use kr_ui::tokens::program_bar as tokens;

use self::view::{BarContent, BarView};
use crate::{DirtySignal, ShellHost, ShellSession, chrome::hidden_popups};

/// Opens, places and closes the bar.
pub(crate) struct ProgramBarHost {
    session: WeakEntity<ShellSession>,
    host: Rc<dyn ShellHost>,
    window: Option<WindowHandle<BarView>>,
    /// The page that the bar is on its way to.
    pending: Option<Rect>,
    /// The bar on screen, and the page it was placed on.
    shown: Option<(Rect, Rect)>,
    /// Rejects an open that a later one, or a hide, overtook.
    serial: u64,
    /// Programs whose bar the user put away.
    hidden: Vec<AgentRecordId>,
    _signal: Subscription,
}

impl ProgramBarHost {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        host: Rc<dyn ShellHost>,
        signal: &Entity<DirtySignal>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            session,
            host,
            window: None,
            pending: None,
            shown: None,
            serial: 0,
            hidden: Vec::new(),
            _signal: cx.observe(signal, |bar, _, cx| bar.sync(cx)),
        }
    }

    pub(crate) fn destroy(&mut self, cx: &mut App) {
        self.hide(cx);
        if let Some(window) = self.window.take() {
            remove_later(window, cx);
        }
    }

    /// Puts the bar away until the program connects again or asks something.
    fn put_away(&mut self, program: AgentRecordId, cx: &mut Context<Self>) {
        self.hidden.push(program);
        self.sync(cx);
    }

    /// What the bar shows and the page it belongs to. A page that fills the
    /// screen keeps it away.
    fn wanted(&self, cx: &App) -> Option<(BarContent, Rect)> {
        let session = self.session.upgrade()?;
        let session = session.read(cx);
        let page = session.layout().card;
        let covered = session.window_state().flags.has(WindowFlag::TabFullscreen);
        if !session.presented() || covered || page.is_empty() {
            return None;
        }
        let content = BarContent::read(session.store().agent(), &self.hidden)?;
        Some((content, page))
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.session.upgrade() {
            let agent = session.read(cx).store().agent();
            self.hidden
                .retain(|id| agent.connections().iter().any(|row| row.id == *id));
        }
        let Some((content, page)) = self.wanted(cx) else {
            self.hide(cx);
            return;
        };
        // A change of the text can change the height.
        let changed = self.window.is_some_and(|window| {
            window
                .update(cx, |view, _, cx| view.update(content, cx))
                .unwrap_or(true)
        });
        let placed = self.shown.is_some_and(|(_, on)| on == page) && !changed;
        if self.pending == Some(page) || (self.pending.is_none() && placed) {
            return;
        }
        self.serial = self.serial.wrapping_add(1);
        self.pending = Some(page);
        let serial = self.serial;
        let weak = cx.weak_entity();
        self.host.with_popup_anchor(
            Box::new(move |parent, cx| {
                drop(weak.update(cx, |bar, cx| bar.open(serial, parent, cx)));
            }),
            cx,
        );
    }

    fn hide(&mut self, cx: &mut App) {
        self.serial = self.serial.wrapping_add(1);
        self.pending = None;
        if self.shown.take().is_none() {
            return;
        }
        let host = Rc::clone(&self.host);
        if let Some(window) = self.window {
            let hidden = window.update(cx, |view, window, cx| {
                view.left();
                hidden_popups::hide(window, cx);
                host.notice_visibility_changed(window, false);
            });
            if hidden.is_err() {
                self.window = None;
            }
        }
    }

    fn open(&mut self, serial: u64, parent: AnyWindowHandle, cx: &mut Context<Self>) {
        if self.serial != serial {
            return;
        }
        let Some((content, page)) = self.wanted(cx) else {
            self.pending = None;
            return;
        };
        let origin = self.origin(parent, cx);
        if let Some(window) = self.window {
            if self.show(window, page, parent, origin, cx) {
                return;
            }
            self.window = None;
            self.shown = None;
            remove_later(window, cx);
        }

        let (placement, extent) = popup_options(
            Rect {
                height: 1.0,
                ..page
            },
            parent,
            origin,
        );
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
        let session = self.session.clone();
        let bar = cx.weak_entity();
        let opened = cx.open_window(options, move |_, cx| {
            cx.new(|_| {
                BarView::new(session, content, move |program, cx| {
                    drop(bar.update(cx, |bar, cx| bar.put_away(program, cx)));
                })
            })
        });
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let result = opened.await;
            cx.update(|cx| {
                let window = match result {
                    Ok(window) => window,
                    Err(error) => {
                        log::warn!("programs: unable to open the bar: {error:#}");
                        drop(this.update(cx, |bar, _| bar.pending = None));
                        return;
                    }
                };
                let kept = this.update(cx, |bar, cx| {
                    bar.serial == serial && bar.adopt(window, parent, origin, cx)
                });
                if kept.ok() != Some(true) {
                    remove_later(window, cx);
                }
            });
        })
        .detach();
    }

    /// Where the corner of `parent` is in the browser window.
    fn origin(&self, parent: AnyWindowHandle, cx: &mut App) -> (f32, f32) {
        let fallback = self.session.upgrade().map(|session| {
            let session = session.read(cx);
            let client = session.window_state().client;
            session.parent_offset_in_frame(parent.window_id(), &session.layout(), client)
        });
        self.host
            .popup_parent_origin(parent, cx)
            .or(fallback)
            .unwrap_or_default()
    }

    /// Takes over the window that has just opened.
    fn adopt(
        &mut self,
        window: WindowHandle<BarView>,
        parent: AnyWindowHandle,
        origin: (f32, f32),
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((_, page)) = self.wanted(cx) else {
            self.pending = None;
            return false;
        };
        self.window = Some(window);
        let shown = self.show(window, page, parent, origin, cx);
        if !shown {
            self.window = None;
            self.pending = None;
        }
        shown
    }

    /// Measures, places and shows the bar. False when its window is gone.
    fn show(
        &mut self,
        window: WindowHandle<BarView>,
        page: Rect,
        parent: AnyWindowHandle,
        origin: (f32, f32),
        cx: &mut Context<Self>,
    ) -> bool {
        let previous = self.shown.map(|(bar, _)| bar);
        let content = self.wanted(cx).map(|(content, _)| content);
        let host = Rc::clone(&self.host);
        let shown = window.update(cx, |view, window, cx| {
            if let Some(content) = content {
                view.update(content, cx);
            }
            let width = tokens::WIDTH.min(px(page.width) - tokens::MARGIN * 2.0);
            let height = measure(view, width.max(px(1.0)), window, cx);
            let bar = place(page, f32::from(width), height);
            if previous.is_none() {
                view.arrived();
            }
            if previous != Some(bar) {
                let (options, extent) = popup_options(bar, parent, origin);
                host.configure_notification_popup(window, true);
                window.set_anchored_popup_hit_bounds(Some(Bounds::new(
                    point(tokens::SHADOW_ROOM, tokens::SHADOW_ROOM),
                    size(px(bar.width), px(bar.height)),
                )));
                hidden_popups::show(window, &options, extent, false, cx);
            }
            if previous.is_none() {
                host.notice_visibility_changed(window, true);
            }
            cx.notify();
            bar
        });
        let Ok(bar) = shown else {
            return false;
        };
        self.pending = None;
        self.shown = Some((bar, page));
        true
    }
}

/// The bar stands in the middle over the lower edge of the page, and grows
/// upwards.
fn place(page: Rect, width: f32, height: f32) -> Rect {
    let margin = tokens::MARGIN.as_f32();
    let width = width.max(1.0);
    let height = height.min(page.height - margin * 2.0).max(1.0);
    Rect {
        x: (page.x + (page.width - width) / 2.0).round(),
        y: (page.y + page.height - margin - height).round(),
        width,
        height,
    }
}

fn remove_later(window: WindowHandle<BarView>, cx: &mut App) {
    cx.defer(move |cx| drop(window.update(cx, |_, window, _| window.remove_window())));
}

fn measure(view: &BarView, width: Pixels, window: &mut Window, cx: &mut Context<BarView>) -> f32 {
    let available = size(AvailableSpace::Definite(width), AvailableSpace::MinContent);
    let mut card = view.card(cx).w(width).into_any_element();
    let measured = window.measure_element(cx.entity_id(), &mut card, available, cx);
    f32::from(measured.height).ceil()
}

/// The window around a bar at `bar`, the room for its shadow included.
fn popup_options(
    bar: Rect,
    parent: AnyWindowHandle,
    origin: (f32, f32),
) -> (PopupOptions, Size<Pixels>) {
    let room = tokens::SHADOW_ROOM;
    let extent = size(
        px(bar.width.max(1.0)) + room * 2.0,
        px(bar.height.max(1.0)) + room * 2.0,
    );
    let corner = point(px(bar.x - origin.0) - room, px(bar.y - origin.1) - room);
    let options = PopupOptions {
        parent,
        anchor_rect: Bounds::new(corner, extent),
        anchor: PopupAnchor::TopLeft,
        gravity: PopupGravity::BottomRight,
        constraint_adjustment: PopupConstraintAdjustment::empty(),
        offset: point(px(0.0), px(0.0)),
        grab: false,
    };
    (options, extent)
}
