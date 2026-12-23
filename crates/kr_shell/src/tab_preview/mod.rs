//! Passive tab hover card and preview surface (`tab_hover_card.cpp`,
//! `tab_preview_surface.cpp`).
//!
//! Uses a lazy, passive (`grab: false`, click-through via
//! [`ShellHost::configure_passive_popup`]) `WindowKind::AnchoredPopup` that
//! never accepts focus or intercepts page clicks. Follows AGENTS.md focus rule 7:
//! does not reopen on a stationary trigger after dismissal until a real exit,
//! and closes immediately before menus, command bar, tab switcher, or editors
//! take focus.

mod view;

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Context, Entity, Subscription, Task,
    WeakEntity, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions,
    point,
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

use self::view::TabPreviewView;

/// Tracks the currently hovered/focused tab preview request, logarithmic hover
/// delay, fast reshow window, and passive anchored popup window.
pub(crate) struct TabPreviewHost {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    host: Rc<dyn ShellHost>,
    popup: Option<WindowHandle<TabPreviewView>>,
    visible: bool,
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
            visible: false,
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
    /// Keyboard focus requests (`pointer = false`) open immediately. Pointer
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
        if self.active_tab == Some(tab) && self.active_request != 0 {
            self.active_anchor = anchor;
            self.sync(cx);
            return;
        }
        if self.active_tab != Some(tab) && self.active_request != 0 {
            if self.visible && self.pointer_preview {
                self.last_exit = Some(Instant::now());
            }
            self.dismiss(false, cx);
        }
        self.pending_tab = Some(tab);
        self.pending_anchor = anchor;
        self.pending_pointer = pointer;
        self.delay_serial = self.delay_serial.wrapping_add(1);
        let serial = self.delay_serial;

        let delay = if !pointer || self.within_reshow_window() {
            Duration::ZERO
        } else {
            self.show_delay
        };
        if delay.is_zero() {
            self.delay_task = None;
            self.open_pending(serial, cx);
            return;
        }

        let weak = cx.weak_entity();
        self.delay_task = Some(cx.spawn(async move |_, cx: &mut AsyncApp| {
            cx.background_executor().timer(delay).await;
            drop(weak.update(cx, |this, cx| {
                this.open_pending(serial, cx);
            }));
        }));
    }

    /// Records a real pointer exit from `tab` (clears stationary suppression
    /// and starts the fast-reshow window if a card was open).
    pub(crate) fn note_exit(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if self.suppressed_tab == Some(tab) {
            self.suppressed_tab = None;
        }
        if self.pending_tab == Some(tab) {
            self.delay_task = None;
            self.pending_tab = None;
            self.delay_serial = self.delay_serial.wrapping_add(1);
        }
        if self.active_tab == Some(tab) {
            self.last_exit = Some(Instant::now());
            self.dismiss(false, cx);
        }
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
            self.note_exit(tab, cx);
        }
    }

    /// Dismisses any open or pending hover card. When `suppress_reopen` is true
    /// (focus rule 7, e.g. menu or editor opening), the same stationary tab
    /// trigger will not reopen until [`Self::note_exit`] runs.
    pub(crate) fn dismiss(&mut self, suppress_reopen: bool, cx: &mut Context<Self>) {
        self.delay_task = None;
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
        let request = std::mem::take(&mut self.active_request);
        self.active_tab = None;
        self.pointer_preview = false;
        self.hide_popup(cx);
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
        self.visible = false;
        self.allow_close.set(true);
        let Some(popup) = self.popup.take() else {
            return;
        };
        drop(popup.update(cx, |view, window, cx| {
            view.clear(cx);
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
            return;
        }
        let request = session_entity.update(cx, |session, cx| session.begin_tab_preview(tab, cx));
        if request == 0 {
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

    fn hide_popup(&mut self, cx: &mut App) {
        let Some(popup) = self.popup else {
            self.visible = false;
            return;
        };
        if !self.visible {
            return;
        }
        self.visible = false;
        let updated = popup.update(cx, |view, window, cx| {
            view.clear(cx);
            hidden_popups::hide(window, cx);
            view.play_exit(window, cx);
        });
        if updated.is_err() {
            self.popup = None;
        }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        if self.active_request == 0 {
            self.hide_popup(cx);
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
            .unwrap_or(thumb_height + 120.0)
            .clamp(1.0, area.height.max(1.0));
        let frame = if area.width > 0.0 {
            let y = if session_entity.read(cx).layout().tabs == TabLayout::Vertical {
                self.active_anchor.y
            } else {
                area.y
            };
            let y = y.clamp(client.y, (client.bottom() - estimated_height).max(client.y));
            Rect {
                x: area.x,
                y,
                width: card_width.max(1.0),
                height: estimated_height,
            }
        } else {
            return;
        };
        let window_size = size(px(frame.width), px(frame.height));
        let anchor_rect = Bounds::new(
            point(px(frame.x - parent_offset.0), px(frame.y - parent_offset.1)),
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
            let shown = popup.update(cx, |view, window, cx| {
                view.sync_from_session(card_width, thumb_height, cx);
                hidden_popups::show(window, &popup_options, window_size, false, cx);
            });
            if shown.is_ok() {
                self.visible = true;
                return;
            }
            self.popup = None;
            self.visible = false;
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
                let mut view = TabPreviewView::new(
                    session_clone,
                    card_width,
                    thumb_height,
                    allow_close,
                    window,
                    cx,
                );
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
