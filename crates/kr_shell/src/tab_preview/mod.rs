//! Passive tab hover card and preview surface (`tab_hover_card.cpp`,
//! `tab_preview_surface.cpp`).
//!
//! Uses a lazy, passive (`grab: false`, click-through via
//! [`ShellHost::configure_passive_popup`]) `WindowKind::AnchoredPopup` that
//! never accepts focus or intercepts page clicks. Follows AGENTS.md focus rule 7:
//! does not reopen on a stationary trigger after dismissal until a real exit,
//! and gives up its tab immediately before menus, command bar, tab switcher, or
//! editors take focus, while its picture fades out on its own.
//!
//! One card serves all tabs. The window it moves in spans the tabs' whole side
//! of the browser and stays put, so going from tab to tab moves no window.

mod motion;
mod picture;
mod snapshot;
mod view;

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Context, Entity, Subscription, Task,
    WeakEntity, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowId, WindowKind,
    WindowOptions, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, size,
};
use kr_core::{
    core::{
        geometry::{Point, Rect},
        ids::TabId,
    },
    model::layout::TabLayout,
    presentation::tab_preview::{
        measure_tab_preview, place_horizontal_tab_preview, place_tab_preview, present_tab_preview,
        tab_preview_show_delay,
    },
};
use kr_ui::tokens::tabs::TAB_HOVER;

use crate::chrome::hidden_popups;
use crate::{Browser, DirtySignal, ShellHost, ShellSession};

use self::view::{CardGeometry, Stage, TabPreviewView};

/// Room for the card's text around its picture until the card is measured.
const TEXT_HEIGHT: f32 = 120.0;

/// The window the card moves in, as it is on screen.
#[derive(Clone, Copy, PartialEq)]
struct Track {
    parent: WindowId,
    /// In client DIPs.
    area: Rect,
}

impl Track {
    fn starts_with(&self, other: &Self) -> bool {
        let start = |track: &Self| Point {
            x: track.area.x,
            y: track.area.y,
        };
        self.parent == other.parent && start(self) == start(other)
    }
}

/// Tracks the currently hovered/focused tab preview request, logarithmic hover
/// delay, fast reshow window, and passive anchored popup window.
pub(crate) struct TabPreviewHost {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    host: Rc<dyn ShellHost>,
    popup: Option<WindowHandle<TabPreviewView>>,
    /// Where the window is, until it is hidden.
    track: Option<Track>,
    /// Hides the window once the card has faded out.
    leaving: Option<Task<()>>,
    /// Dismisses the card unless the pointer reaches a tab again before.
    linger: Option<Task<()>>,
    active_request: u32,
    active_tab: Option<TabId>,
    active_anchor: Rect,
    pointer_preview: bool,
    show_delay: Duration,
    last_exit: Option<Instant>,
    /// Blocks re-opening on the same stationary pointer trigger after dismissal
    /// until an explicit exit arrives (AGENTS.md focus rule 7).
    suppressed_tab: Option<TabId>,
    pending_tab: Option<TabId>,
    pending_anchor: Rect,
    pending_pointer: bool,
    suppressed_anchor: Rect,
    opening: bool,
    measured_height: Option<f32>,
    delay_serial: u64,
    delay_task: Option<Task<()>>,
    allow_close: Rc<Cell<bool>>,
    _subscriptions: Vec<Subscription>,
}

impl TabPreviewHost {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        host: Rc<dyn ShellHost>,
        signal: &Entity<DirtySignal>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subscriptions = Vec::with_capacity(1);
        subscriptions.push(cx.observe(signal, |this, _, cx| {
            this.sync(cx);
        }));
        Self {
            session,
            browser,
            host,
            popup: None,
            track: None,
            leaving: None,
            linger: None,
            active_request: 0,
            active_tab: None,
            active_anchor: Rect::default(),
            pointer_preview: false,
            show_delay: Duration::from_millis(u64::from(TAB_HOVER.show_delay_minimum_ms)),
            last_exit: None,
            suppressed_tab: None,
            pending_tab: None,
            pending_anchor: Rect::default(),
            pending_pointer: false,
            suppressed_anchor: Rect::default(),
            opening: false,
            measured_height: None,
            delay_serial: 0,
            delay_task: None,
            allow_close: Rc::new(Cell::new(false)),
            _subscriptions: subscriptions,
        }
    }

    /// Updates the logarithmic show delay from the widest tab between minimum
    /// and standard widths (`tab_list.cpp:667`).
    pub(crate) fn set_show_delay(&mut self, width: f32, minimum: f32, standard: f32) {
        self.show_delay = tab_preview_show_delay(width, minimum, standard);
    }

    /// Schedules a passive hover card for `tab` at `anchor` (client DIPs).
    ///
    /// A card that is on screen goes on to `tab` at once. Otherwise keyboard
    /// focus requests (`pointer = false`) open immediately, and pointer
    /// requests wait for the logarithmic delay unless leaving an open card
    /// happened within `reshow_within_ms`.
    pub(crate) fn schedule(
        &mut self,
        tab: TabId,
        anchor: Rect,
        pointer: bool,
        cx: &mut Context<Self>,
    ) {
        if pointer && self.suppressed_tab == Some(tab) {
            return;
        }
        self.linger = None;
        if self.active_tab == Some(tab) && self.active_request != 0 {
            self.active_anchor = anchor;
            self.sync(cx);
            return;
        }
        self.pending_tab = Some(tab);
        self.pending_anchor = anchor;
        self.pending_pointer = pointer;
        self.delay_serial = self.delay_serial.wrapping_add(1);
        let serial = self.delay_serial;

        let goes_on = self.active_request != 0 || self.track.is_some();
        if !pointer || goes_on || self.within_reshow_window() || self.show_delay.is_zero() {
            self.delay_task = None;
            self.open_pending(serial, cx);
            return;
        }

        let delay = self.show_delay;
        let weak = cx.weak_entity();
        self.delay_task = Some(cx.spawn(async move |_, cx: &mut AsyncApp| {
            cx.background_executor().timer(delay).await;
            drop(weak.update(cx, |this, cx| {
                this.open_pending(serial, cx);
            }));
        }));
    }

    /// Records a real pointer exit from `tab` (clears stationary suppression
    /// and starts the fast-reshow window if a card was open). The card stays
    /// for a moment, as the pointer may be on its way to the next tab.
    pub(crate) fn note_exit(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if self.suppressed_tab == Some(tab) {
            self.suppressed_tab = None;
        }
        if self.pending_tab == Some(tab) {
            self.delay_task = None;
            self.pending_tab = None;
            self.delay_serial = self.delay_serial.wrapping_add(1);
        }
        if self.active_tab != Some(tab) {
            return;
        }
        if self.track.is_none() {
            self.leave_tab(cx);
        } else if self.linger.is_none() {
            // Later reports of the same exit must not put it off.
            let linger = Duration::from_millis(u64::from(TAB_HOVER.linger_ms));
            self.linger = Some(cx.spawn(async move |weak, cx: &mut AsyncApp| {
                cx.background_executor().timer(linger).await;
                drop(weak.update(cx, Self::leave_tab));
            }));
        }
    }

    /// Dismisses the card because the pointer is on no tab any more.
    fn leave_tab(&mut self, cx: &mut Context<Self>) {
        self.last_exit = Some(Instant::now());
        self.dismiss(false, cx);
    }

    pub(crate) const fn has_pointer_target(&self) -> bool {
        self.pointer_preview || self.pending_tab.is_some() || self.suppressed_tab.is_some()
    }

    pub(crate) fn refresh_pointer(
        &mut self,
        point: Point,
        owns_pointer: bool,
        cx: &mut Context<Self>,
    ) {
        let outside = |rect: Rect| !owns_pointer || !rect.contains(point);
        if let Some(tab) = self
            .suppressed_tab
            .filter(|_| outside(self.suppressed_anchor))
        {
            self.note_exit(tab, cx);
        }
        if self.pending_pointer
            && outside(self.pending_anchor)
            && let Some(tab) = self.pending_tab
        {
            self.note_exit(tab, cx);
        }
        if self.pointer_preview
            && outside(self.active_anchor)
            && let Some(tab) = self.active_tab
        {
            if owns_pointer {
                self.note_exit(tab, cx);
            } else {
                // Over the page, so not on its way to another tab.
                self.leave_tab(cx);
            }
        }
    }

    /// Dismisses any open or pending hover card. When `suppress_reopen` is true
    /// (focus rule 7, e.g. menu or editor opening), the same stationary tab
    /// trigger will not reopen until [`Self::note_exit`] runs.
    pub(crate) fn dismiss(&mut self, suppress_reopen: bool, cx: &mut Context<Self>) {
        self.delay_task = None;
        self.linger = None;
        self.delay_serial = self.delay_serial.wrapping_add(1);
        if suppress_reopen {
            self.suppressed_tab = self.active_tab.or(self.pending_tab);
            self.suppressed_anchor = if self.active_tab.is_some() {
                self.active_anchor
            } else {
                self.pending_anchor
            };
        }
        self.pending_tab = None;
        self.active_tab = None;
        self.pointer_preview = false;
        self.leave(cx);
        self.end_request(cx);
    }

    fn end_request(&mut self, cx: &mut Context<Self>) {
        let request = std::mem::take(&mut self.active_request);
        if request != 0 {
            let browser = Rc::clone(&self.browser);
            let session = self.session.clone();
            cx.defer(move |cx| {
                browser.cancel_tab_preview(request, cx);
                if let Some(session_entity) = session.upgrade() {
                    session_entity.update(cx, |session, cx| {
                        session.end_tab_preview(request, cx);
                    });
                }
            });
        }
    }

    pub(crate) fn destroy(&mut self, cx: &mut App) {
        self.delay_task = None;
        self.delay_serial = self.delay_serial.wrapping_add(1);
        self.active_request = 0;
        self.active_tab = None;
        self.pending_tab = None;
        self.track = None;
        self.leaving = None;
        self.linger = None;
        self.allow_close.set(true);
        let Some(popup) = self.popup.take() else {
            return;
        };
        drop(popup.update(cx, |_, window, _| {
            window.hide_anchored_popup();
            window.remove_window();
        }));
    }

    fn within_reshow_window(&self) -> bool {
        self.last_exit.is_some_and(|at| {
            at.elapsed() <= Duration::from_millis(u64::from(TAB_HOVER.reshow_within_ms))
        })
    }

    fn open_pending(&mut self, serial: u64, cx: &mut Context<Self>) {
        if self.delay_serial != serial {
            return;
        }
        let Some(tab) = self.pending_tab.take() else {
            return;
        };
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let (presented, blocked, tab_exists) = {
            let guard = session_entity.read(cx);
            (
                guard.presented(),
                guard.has_owning_transient_surface(),
                guard.store().tabs().find(tab).is_some(),
            )
        };
        if !presented || blocked || !tab_exists {
            self.dismiss(false, cx);
            return;
        }
        self.end_request(cx);
        let request = session_entity.update(cx, |session, cx| session.begin_tab_preview(tab, cx));
        if request == 0 {
            self.dismiss(false, cx);
            return;
        }
        self.active_request = request;
        self.active_tab = Some(tab);
        self.active_anchor = self.pending_anchor;
        self.pointer_preview = self.pending_pointer;
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            browser.request_tab_preview(request, tab, cx);
        });
        self.sync(cx);
    }

    /// Fades the card out and hides its window after that. The window takes no
    /// input, so whatever dismissed the card needn't wait for it.
    fn leave(&mut self, cx: &mut Context<Self>) {
        if self.track.is_none() || self.leaving.is_some() {
            return;
        }
        let presented = self
            .session
            .upgrade()
            .is_some_and(|session| session.read(cx).presented());
        let left = self
            .popup
            .filter(|_| presented)
            .and_then(|popup| popup.update(cx, |view, _, cx| view.leave(cx)).ok())
            .unwrap_or(Duration::ZERO);
        if left.is_zero() {
            self.hide(cx);
            return;
        }
        self.leaving = Some(cx.spawn(async move |weak, cx: &mut AsyncApp| {
            cx.background_executor().timer(left).await;
            drop(weak.update(cx, |this, cx| this.hide(cx)));
        }));
    }

    fn hide(&mut self, cx: &mut App) {
        self.leaving = None;
        self.track = None;
        let Some(popup) = self.popup else {
            return;
        };
        let updated = popup.update(cx, |view, window, cx| {
            hidden_popups::hide(window, cx);
            view.clear(window, cx);
        });
        if updated.is_err() {
            self.popup = None;
        }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        if self.active_request == 0 {
            self.leave(cx);
            return;
        }
        let Some(session_entity) = self.session.upgrade() else {
            self.destroy(cx);
            return;
        };
        let (presented, blocked, client, layout, matches_request, area) = {
            let guard = session_entity.read(cx);
            let store = guard.store();
            let layout = guard.layout();
            let client = guard.window_state().client;
            let horizontal = layout.tabs != TabLayout::Vertical;
            let strip_visible = if horizontal {
                layout.tab_strip_visible
            } else {
                layout.sidebar_visible
            };
            let visible_tabs = if horizontal {
                layout.tab_strip
            } else {
                layout.sidebar
            };
            let anchor = self.active_anchor;
            let anchor_visible = strip_visible
                && !anchor.is_empty()
                && anchor.right() > visible_tabs.x
                && anchor.x < visible_tabs.right()
                && anchor.bottom() > visible_tabs.y
                && anchor.y < visible_tabs.bottom();
            let preview = present_tab_preview(
                store.tab_preview(),
                store.tabs(),
                store.settings().appearance().flags,
            );
            let matches = preview.is_some_and(|p| {
                Some(p.tab) == self.active_tab && p.request_id == self.active_request
            });
            let height = self.measured_height.unwrap_or(client.height);
            let area = if !anchor_visible {
                Rect::default()
            } else if horizontal {
                place_horizontal_tab_preview(
                    client,
                    layout.toolbar,
                    anchor,
                    height,
                    store.window().right_to_left,
                )
            } else {
                place_tab_preview(
                    client,
                    layout.sidebar,
                    anchor,
                    height,
                    layout.sidebar_on_right,
                )
            };
            (
                guard.presented(),
                guard.has_owning_transient_surface(),
                client,
                layout,
                matches,
                area,
            )
        };
        if !presented || blocked || !matches_request || area.is_empty() {
            self.dismiss(blocked, cx);
            return;
        }
        let metrics = measure_tab_preview(area.width);
        let request = self.active_request;
        let weak = cx.weak_entity();
        self.host.with_popup_anchor(
            Box::new(move |parent, cx| {
                drop(weak.update(cx, |this, cx| {
                    if this.active_request == request {
                        this.show_for_parent(
                            parent,
                            client,
                            layout.sidebar_on_right,
                            area,
                            metrics.width,
                            metrics.thumbnail_height,
                            cx,
                        );
                    }
                }));
            }),
            cx,
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "passes the pre-validated placement snapshot without re-borrowing session"
    )]
    fn show_for_parent(
        &mut self,
        parent: AnyWindowHandle,
        client: Rect,
        _sidebar_on_right: bool,
        area: Rect,
        card_width: f32,
        thumb_height: f32,
        cx: &mut Context<Self>,
    ) {
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let parent_offset = self
            .host
            .popup_parent_origin(parent, cx)
            .unwrap_or_else(|| {
                let guard = session_entity.read(cx);
                guard.parent_offset_in_frame(parent.window_id(), &guard.layout(), client)
            });
        let estimated_height = self
            .measured_height
            .unwrap_or(thumb_height + TEXT_HEIGHT)
            .clamp(1.0, area.height.max(1.0));
        if area.width <= 0.0 {
            return;
        }
        let vertical = session_entity.read(cx).layout().tabs == TabLayout::Vertical;
        let y = if vertical {
            self.active_anchor.y
        } else {
            area.y
        };
        let y = y.clamp(client.y, (client.bottom() - estimated_height).max(client.y));
        let card_width = card_width.max(1.0);
        let mut track = Track {
            parent: parent.window_id(),
            area: if vertical {
                Rect {
                    x: area.x,
                    y: client.y,
                    width: card_width,
                    height: client.height.max(1.0),
                }
            } else {
                Rect {
                    x: client.x,
                    y,
                    width: client.width.max(1.0),
                    height: estimated_height
                        .max(thumb_height + TEXT_HEIGHT)
                        .min((client.bottom() - y).max(1.0)),
                }
            },
        };
        let stage = match self.track {
            None => Stage::Hidden,
            Some(shown) if shown.starts_with(&track) => {
                if !vertical {
                    // The window stays as tall as the tallest card needed it.
                    track.area.height = track.area.height.max(shown.area.height);
                }
                Stage::Ready
            }
            Some(_) => Stage::Moving,
        };
        let (left, top) = (area.x - track.area.x, y - track.area.y);
        let card = move |scale: f32| CardGeometry {
            // The card rests on whole device pixels.
            place: point(
                px((left * scale).round() / scale),
                px((top * scale).round() / scale),
            ),
            width: card_width,
            thumbnail_height: thumb_height,
        };
        let window_size = size(px(track.area.width), px(track.area.height));
        let anchor_rect = Bounds::new(
            point(
                px(track.area.x - parent_offset.0),
                px(track.area.y - parent_offset.1),
            ),
            window_size,
        );
        let popup_options = PopupOptions {
            parent,
            anchor_rect,
            anchor: PopupAnchor::TopLeft,
            gravity: PopupGravity::BottomRight,
            constraint_adjustment: PopupConstraintAdjustment::empty(),
            offset: point(px(0.0), px(0.0)),
            grab: false,
        };

        if let Some(popup) = self.popup {
            self.leaving = None;
            let placed = self.track == Some(track);
            let shown = popup.update(cx, |view, window, cx| {
                view.show(card(window.scale_factor()), stage, cx);
                if !placed {
                    hidden_popups::show(window, &popup_options, window_size, false, cx);
                }
            });
            if shown.is_ok() {
                self.track = Some(track);
                return;
            }
            self.popup = None;
            self.track = None;
        }

        if self.opening {
            return;
        }
        self.opening = true;
        let request = self.active_request;
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.0), px(0.0)),
                window_size,
            ))),
            titlebar: None,
            focus: false,
            show: false,
            kind: WindowKind::AnchoredPopup(popup_options),
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            topmost_direct_composition: true,
            ..WindowOptions::default()
        };
        let session_clone = self.session.clone();
        let host = Rc::clone(&self.host);
        let allow_close = Rc::clone(&self.allow_close);
        let teardown = Rc::clone(&self.allow_close);
        let measure_target = cx.weak_entity();
        let opened = cx.open_window(options, move |window, cx| {
            host.configure_passive_popup(window);
            cx.new(|cx| {
                let card = card(window.scale_factor());
                let mut view = TabPreviewView::new(session_clone, card, allow_close, window, cx);
                view.on_measure(move |height, cx| {
                    let _measured = measure_target.update(cx, |this, cx| {
                        if this.measured_height != Some(height) && this.active_request != 0 {
                            this.measured_height = Some(height);
                            this.sync(cx);
                        }
                    });
                });
                view
            })
        });
        let weak_self = cx.weak_entity();
        cx.spawn(async move |_, cx: &mut AsyncApp| {
            let result = opened.await;
            if let Ok(window) = result
                && (teardown.get() || weak_self.upgrade().is_none())
            {
                teardown.set(true);
                let _closed = window.update(cx, |_, window, _| window.remove_window());
                return;
            }
            drop(weak_self.update(cx, |this, cx| {
                this.opening = false;
                match result {
                    Ok(window) => {
                        this.popup = Some(window);
                        if this.active_request != 0 {
                            this.sync(cx);
                        }
                    }
                    Err(error) => {
                        log::warn!("tab_preview: failed to open hover card window: {error:#}");
                        if this.active_request == request {
                            this.dismiss(false, cx);
                        }
                    }
                }
            }));
        })
        .detach();
    }
}
