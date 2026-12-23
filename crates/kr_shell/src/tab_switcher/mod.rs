//! Ctrl+Tab visual tab switcher (`tab_switcher.cpp:1-279`).
//!
//! Uses a lazy retained `WindowKind::AnchoredPopup` (`grab: true`) covering the
//! page/client area with a translucent backdrop (or solid fallback under high
//! contrast), rendering one horizontal row of up to [`TAB_SWITCHER_PAGE_SIZE`]
//! thumbnail cards. Ownership lasts until the native popup finishes hiding.

mod view;

use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Context, Entity, Subscription,
    WeakEntity, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions,
    point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, size,
};
use kr_core::{
    core::geometry::Rect, model::tab_switcher::TAB_SWITCHER_PAGE_SIZE,
    presentation::tab_switcher::measure_tab_switcher,
};

use crate::chrome::hidden_popups;
use crate::{Browser, DirtySignal, ShellHost, ShellSession};

use self::view::TabSwitcherView;

/// Coordinates the retained Ctrl+Tab switcher popup for one [`ShellSession`].
pub(crate) struct TabSwitcherHost {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    host: Rc<dyn ShellHost>,
    popup: Option<WindowHandle<TabSwitcherView>>,
    visible: bool,
    columns: usize,
    pending_serial: u64,
    opening: Option<u64>,
    allow_close: Rc<Cell<bool>>,
    _subscriptions: Vec<Subscription>,
}

impl TabSwitcherHost {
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
            columns: TAB_SWITCHER_PAGE_SIZE,
            pending_serial: 0,
            opening: None,
            allow_close: Rc::new(Cell::new(false)),
            _subscriptions: subscriptions,
        }
    }

    /// Number of columns currently displayed on the visible page.
    #[must_use]
    pub(crate) const fn columns(&self) -> usize {
        self.columns
    }

    /// Whether the switcher popup currently owns input.
    #[must_use]
    pub(crate) const fn is_open(&self) -> bool {
        self.visible
    }

    pub(crate) fn hide(&mut self, cx: &mut App) {
        self.pending_serial = self.pending_serial.wrapping_add(1);
        self.opening = None;
        let Some(popup) = self.popup else {
            self.visible = false;
            return;
        };
        if !self.visible {
            return;
        }
        self.visible = false;
        let host = Rc::clone(&self.host);
        let updated = popup.update(cx, |view, window, cx| {
            view.prepare_hidden(window);
            hidden_popups::hide(window, cx);
            host.popup_visibility_changed(window, false);
        });
        if updated.is_err() {
            self.popup = None;
            retry_remove(popup, Rc::clone(&self.host), cx);
        }
    }

    pub(crate) fn destroy(&mut self, cx: &mut App) {
        self.pending_serial = self.pending_serial.wrapping_add(1);
        self.opening = None;
        self.visible = false;
        let Some(popup) = self.popup.take() else {
            return;
        };
        self.allow_close.set(true);
        let result = popup.update(cx, |view, window, _| {
            view.prepare_hidden(window);
            window.hide_anchored_popup();
            self.host.popup_visibility_changed(window, false);
            window.remove_window();
        });
        if result.is_err() {
            retry_remove(popup, Rc::clone(&self.host), cx);
        }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            self.destroy(cx);
            return;
        };
        let (presented, open, count, page_rect) = {
            let guard = session_entity.read(cx);
            let switcher = guard.store().tab_switcher();
            let layout = guard.layout();
            let client = guard.window_state().client;
            let page = if layout.card.is_empty() {
                client
            } else {
                layout.card
            };
            let first = switcher.selected / TAB_SWITCHER_PAGE_SIZE * TAB_SWITCHER_PAGE_SIZE;
            let count = switcher
                .tabs
                .len()
                .saturating_sub(first)
                .min(TAB_SWITCHER_PAGE_SIZE);
            (guard.presented(), switcher.open, count, page)
        };
        if !presented || !open || page_rect.is_empty() {
            self.hide(cx);
            return;
        }
        let metrics = measure_tab_switcher(page_rect, count.max(1));
        self.columns = metrics.columns;

        if self.visible
            && let Some(popup) = self.popup
        {
            let updated = popup.update(cx, |view, window, cx| {
                view.sync_from_session(page_rect, metrics, window, cx);
            });
            if updated.is_ok() {
                return;
            }
            self.popup = None;
            self.visible = false;
        }

        if self.opening.is_some() {
            return;
        }
        self.pending_serial = self.pending_serial.wrapping_add(1);
        let serial = self.pending_serial;
        let weak = cx.weak_entity();
        self.host.with_popup_anchor(
            Box::new(move |parent, cx| {
                drop(weak.update(cx, |this, cx| {
                    this.complete_open(parent, serial, page_rect, cx);
                }));
            }),
            cx,
        );
    }

    fn complete_open(
        &mut self,
        parent: AnyWindowHandle,
        serial: u64,
        page_rect: Rect,
        cx: &mut Context<Self>,
    ) {
        if self.pending_serial != serial {
            return;
        }
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let (presented, open, count, parent_offset) = {
            let guard = session_entity.read(cx);
            let switcher = guard.store().tab_switcher();
            let first = switcher.selected / TAB_SWITCHER_PAGE_SIZE * TAB_SWITCHER_PAGE_SIZE;
            let count = switcher
                .tabs
                .len()
                .saturating_sub(first)
                .min(TAB_SWITCHER_PAGE_SIZE);
            let client = guard.window_state().client;
            let offset = guard.parent_offset_in_frame(parent.window_id(), &guard.layout(), client);
            (guard.presented(), switcher.open, count, offset)
        };
        if !presented || !open || page_rect.is_empty() {
            return;
        }
        let metrics = measure_tab_switcher(page_rect, count.max(1));
        self.columns = metrics.columns;
        let window_size = size(px(page_rect.width.max(1.0)), px(page_rect.height.max(1.0)));
        let anchor_rect = Bounds::new(
            point(
                px(page_rect.x - parent_offset.0),
                px(page_rect.y - parent_offset.1),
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
            let host = Rc::clone(&self.host);
            let shown = popup.update(cx, |view, window, cx| {
                view.sync_from_session(page_rect, metrics, window, cx);
                view.prepare_shown(window, cx);
                hidden_popups::show(window, &popup_options, window_size, false, cx);
                host.popup_visibility_changed(window, true);
            });
            if shown.is_ok() {
                self.visible = true;
                return;
            }
            self.popup = None;
            self.visible = false;
        }

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.0), px(0.0)),
                window_size,
            ))),
            titlebar: None,
            focus: false,
            show: false,
            kind: WindowKind::AnchoredPopup(popup_options.clone()),
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            // The menu backdrop takes the bottom composition slot.
            topmost_direct_composition: true,
            ..WindowOptions::default()
        };
        let session_clone = self.session.clone();
        let browser = Rc::clone(&self.browser);
        let allow_close = Rc::clone(&self.allow_close);
        self.opening = Some(serial);
        let opened = cx.open_window(options, move |window, cx| {
            cx.new(|cx| {
                TabSwitcherView::new(
                    session_clone,
                    browser,
                    page_rect,
                    metrics,
                    allow_close,
                    window,
                    cx,
                )
            })
        });
        let weak_self = cx.weak_entity();
        let host = Rc::clone(&self.host);
        cx.spawn(async move |_, cx: &mut AsyncApp| {
            let opened = opened.await;
            cx.update(|cx| {
                let shown = weak_self
                    .update(cx, |this, cx| {
                        if this.opening != Some(serial) {
                            return false;
                        }
                        this.opening = None;
                        let Ok(popup) = &opened else {
                            if let Err(error) = &opened {
                                log::warn!("tab_switcher: failed to open popup window: {error:#}");
                            }
                            return false;
                        };
                        if !this.session.upgrade().is_some_and(|session| {
                            let model = session.read(cx);
                            model.presented() && model.store().tab_switcher().open
                        }) {
                            return false;
                        }
                        this.popup = Some(*popup);
                        this.visible = true;
                        if popup
                            .update(cx, |view, window, cx| {
                                view.sync_from_session(page_rect, metrics, window, cx);
                                view.prepare_shown(window, cx);
                                host.popup_visibility_changed(window, true);
                                window.show_anchored_popup(&popup_options, window_size, false);
                            })
                            .is_ok()
                        {
                            return true;
                        }
                        this.popup = None;
                        this.visible = false;
                        false
                    })
                    .unwrap_or(false);
                if !shown && let Ok(popup) = opened {
                    retry_remove(popup, host, cx);
                }
            });
        })
        .detach();
    }
}

fn retry_remove(popup: WindowHandle<TabSwitcherView>, host: Rc<dyn ShellHost>, cx: &mut App) {
    cx.defer(move |cx| {
        drop(cx.update_window(popup.into(), |_, window, _| {
            window.hide_anchored_popup();
            host.popup_visibility_changed(window, false);
            window.remove_window();
        }));
    });
}
