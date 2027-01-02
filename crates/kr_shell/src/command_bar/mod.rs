//! Command bar / address popup controller (`command_bar.cpp:1-828`).
//!
//! Coordinates [`CommandBarView`] popup lifetime via [`ShellHost::with_popup_anchor`],
//! `WindowKind::AnchoredPopup`, [`CommandBarGeometry`], and `Store` signal updates.

mod ask_hint;
pub(crate) mod bar_menu;
pub(crate) mod chat_frame;
pub(crate) mod chat_rows;
mod edge_shimmer;
mod edge_shimmer_raster;
mod engine_icon;
mod engine_menu;
mod geometry;
mod launcher_motion;
mod microphone;
pub(crate) mod resting_bar;
mod suggestion_list;
mod suggestion_motion;
mod view;
mod voice_glow;
mod voice_glow_raster;
mod voice_glow_timeline;

use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Subscription, WeakEntity,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, size,
};
use kr_core::{
    presentation::address::{CommandBar, CommandBarPlacement, present_command_bar},
    state::command_bar::BarMode,
};

use crate::chrome::hidden_popups;
use crate::{
    Browser, DirtySignal, ShellHost, ShellSession, TextInputSurface,
    address::effects::dispatch_address_effects,
};

use self::{
    chat_frame::Draft,
    geometry::{CommandBarGeometry, Surroundings},
    view::CommandBarView,
};

pub(crate) struct AddressEditRequest {
    pub(crate) position: kr_core::core::geometry::Rect,
    pub(crate) serial: u32,
    pub(crate) tab: Option<kr_core::core::ids::TabId>,
    pub(crate) interaction: u64,
    pub(crate) eligible: Box<dyn FnOnce() -> bool>,
}

/// Coordinates opening, repositioning, syncing, and closing the active command bar
/// popup for one [`ShellSession`].
pub(crate) struct CommandBarHost {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    host: Rc<dyn ShellHost>,
    popup: Option<WindowHandle<CommandBarView>>,
    visible: bool,
    active_serial: u32,
    active_geometry: Option<CommandBarGeometry>,
    clipboard_serial: Option<u32>,
    clipboard_link: Option<Rc<str>>,
    pending_request_serial: u64,
    pending_open_serial: Option<u32>,
    popup_programmatic_close: Rc<Cell<bool>>,
    allow_close: Rc<Cell<bool>>,
    _subscriptions: Vec<Subscription>,
}

impl CommandBarHost {
    pub(crate) fn dismiss_edit_menu(&self, cx: &mut App) {
        if let Some(popup) = self.popup {
            kr_ui::text_menu::close(AnyWindowHandle::from(popup).window_id(), cx);
        }
    }

    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        host: Rc<dyn ShellHost>,
        signal: &gpui::Entity<DirtySignal>,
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
            active_serial: 0,
            active_geometry: None,
            clipboard_serial: None,
            clipboard_link: None,
            pending_request_serial: 0,
            pending_open_serial: None,
            popup_programmatic_close: Rc::new(Cell::new(false)),
            allow_close: Rc::new(Cell::new(false)),
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn hide(&mut self, cx: &mut App) {
        self.pending_open_serial = None;
        self.pending_request_serial = self.pending_request_serial.wrapping_add(1);
        self.active_geometry = None;
        let serial = std::mem::take(&mut self.active_serial);

        let Some(popup) = self.popup else {
            self.visible = false;
            return;
        };
        if !self.visible {
            return;
        }
        self.visible = false;
        log::info!(target: "krypton_ui::popup_lifecycle", "command_bar: hide serial {serial}");
        self.popup_programmatic_close.set(true);
        let presented = self
            .session
            .upgrade()
            .is_some_and(|session| session.read(cx).presented());
        let host = Rc::clone(&self.host);
        let updated = popup.update(cx, |view, window, cx| {
            view.prepare_hidden(window, cx);
            hidden_popups::hide(window, cx);
            if presented {
                view.play_launcher_exit(window, cx);
            }
            host.popup_visibility_changed(window, false);
        });
        if updated.is_err() {
            self.popup = None;
            self.allow_close.set(true);
            // An input callback can lease this window until the effect exits.
            // This handle is retired and cannot be reused by a newer open.
            cx.defer(move |cx| {
                drop(popup.update(cx, |view, window, cx| {
                    view.prepare_hidden(window, cx);
                    window.hide_anchored_popup();
                    host.popup_visibility_changed(window, false);
                    window.remove_window();
                }));
            });
        }
    }

    pub(crate) fn destroy(&mut self, cx: &mut App) {
        self.pending_open_serial = None;
        self.pending_request_serial = self.pending_request_serial.wrapping_add(1);
        self.active_geometry = None;
        self.active_serial = 0;
        self.visible = false;

        let Some(popup) = self.popup.take() else {
            return;
        };
        self.popup_programmatic_close.set(true);
        self.allow_close.set(true);
        drop(popup.update(cx, |view, window, cx| {
            view.prepare_hidden(window, cx);
            window.hide_anchored_popup();
            window.remove_window();
        }));
    }

    /// Offers a copied link that was found after the bar opened, unless the bar is
    /// in use or gone by now.
    fn offer_link(&mut self, serial: u32, link: &str, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let guard = session.read(cx);
        let bar = guard.store().command_bar();
        if !bar.open
            || bar.open_serial != serial
            || !bar.text.is_empty()
            || self.clipboard_serial != Some(serial)
        {
            return;
        }
        let first_row = bar.selected().is_none_or(|row| row == 0);
        let link: Rc<str> = Rc::from(link);
        self.clipboard_link = Some(Rc::clone(&link));
        if let Some(popup) = self.popup
            && self.visible
            && self.active_serial == serial
        {
            drop(popup.update(cx, |view, _, _| view.offer_link(link, first_row)));
        }
        self.sync(cx);
    }

    /// Where the bar's card goes, and how high it is.
    fn measure(
        &self,
        session: &ShellSession,
        bar: &CommandBar<'_>,
        cx: &App,
    ) -> Option<CommandBarGeometry> {
        let window = session.window_state();
        let around = Surroundings {
            client: window.client,
            anchor: bar.anchor.or_else(|| session.address_anchor()),
            page: session.layout().card,
            scale_factor: window.scale_factor,
        };
        let draft = (bar.mode == BarMode::Chat).then(|| Draft {
            text: &session.store().agent().draft.text,
            text_system: cx.text_system(),
        });
        CommandBarGeometry::compute(
            bar,
            around,
            draft.as_ref(),
            session.resolved_theme(cx),
            self.clipboard_link.is_some(),
            if bar.mode == BarMode::Chat {
                0.0
            } else {
                session.plugin_slot_height(kr_core::plugin::slots::SlotId::CommandBarResults, cx)
            },
        )
    }

    pub(crate) fn sync(&mut self, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            self.destroy(cx);
            return;
        };

        let mut link_search = None;
        let snapshot = {
            let guard = session_entity.read(cx);
            if guard.presented() {
                let store = guard.store();
                let bar = present_command_bar(store, &guard.layout());
                let stale_auto = bar
                    .automatic_focus
                    .is_some_and(|expected| expected != guard.input_generation());
                let waiting_for_anchor = !bar.address_only
                    && bar.placement == CommandBarPlacement::Attached
                    && bar.anchor.or_else(|| guard.address_anchor()).is_none();
                if !bar.open || bar.mode.stays_local() || !bar.nothing_typed {
                    self.clipboard_link = None;
                }
                if bar.open && self.clipboard_serial != Some(bar.open_serial) {
                    self.clipboard_serial = Some(bar.open_serial);
                    if !bar.address_only && !bar.mode.stays_local() && bar.nothing_typed {
                        self.clipboard_link = self.host.new_clipboard_link().map(Rc::from);
                        link_search = self
                            .host
                            .find_clipboard_link()
                            .map(|link| (bar.open_serial, link));
                    }
                }
                let geometry = self.measure(guard, &bar, cx);
                Some((
                    bar.open,
                    bar.open_serial,
                    bar.automatic_focus,
                    stale_auto,
                    waiting_for_anchor,
                    geometry,
                ))
            } else {
                None
            }
        };

        if let Some((serial, link)) = link_search {
            cx.spawn(async move |popup, cx| {
                if let Some(link) = link.await {
                    drop(popup.update(cx, |popup, cx| popup.offer_link(serial, &link, cx)));
                }
            })
            .detach();
        }

        let Some((open, open_serial, automatic_focus, stale_auto, waiting_for_anchor, geometry)) =
            snapshot
        else {
            self.hide(cx);
            return;
        };

        if !open {
            self.hide(cx);
            return;
        }

        if stale_auto {
            self.hide(cx);
            let session_ref = session_entity;
            cx.defer(move |cx| {
                session_ref.update(cx, |session, cx| {
                    let effects = session.store_mut().dismiss_address();
                    session.apply_address_changes(effects.changes, cx);
                    dispatch_address_effects(session, effects, cx);
                });
            });
            return;
        }

        if waiting_for_anchor {
            self.hide(cx);
            return;
        }

        let Some(geometry) = geometry else {
            self.hide(cx);
            return;
        };

        // Already open and visible for the same `open_serial`: update geometry/store
        // in place unless the card origin shifted across anchors.
        if self.visible
            && let Some(popup) = self.popup
            && self.active_serial == open_serial
        {
            let origin_moved = self.active_geometry.is_some_and(|prev| {
                (prev.window_bounds.x - geometry.window_bounds.x).abs() > 0.5
                    || (prev.window_bounds.y - geometry.window_bounds.y).abs() > 0.5
            });
            if !origin_moved {
                self.active_geometry = Some(geometry);
                let updated = popup.update(cx, |view, window, cx| {
                    view.update_geometry(geometry, window, cx);
                    view.sync_from_store(window, cx);
                });
                if updated.is_ok() {
                    session_entity.update(cx, |session, cx| {
                        session.store_mut().record_presented_command_bar();
                        Self::show_address_edit_menu(popup, open_serial, geometry, cx);
                    });
                    return;
                }
                self.popup = None;
                self.visible = false;
            }
        }

        if self.pending_open_serial == Some(open_serial) {
            return;
        }

        self.pending_open_serial = Some(open_serial);
        self.pending_request_serial = self.pending_request_serial.wrapping_add(1);
        let request_serial = self.pending_request_serial;
        let weak_host = cx.weak_entity();
        let expected_auto_focus = automatic_focus;

        self.host.with_popup_anchor(
            Box::new(move |parent, cx| {
                drop(weak_host.update(cx, |this, cx| {
                    this.complete_popup_open(
                        parent,
                        request_serial,
                        open_serial,
                        expected_auto_focus,
                        cx,
                    );
                }));
            }),
            cx,
        );
    }

    fn show_address_edit_menu(
        popup: WindowHandle<CommandBarView>,
        serial: u32,
        geometry: CommandBarGeometry,
        cx: &mut Context<ShellSession>,
    ) {
        let weak = cx.weak_entity();
        cx.defer(move |cx| {
            let Some(session) = weak.upgrade() else {
                return;
            };
            let Some(position) =
                session.update(cx, |session, _| session.take_address_edit_point(serial))
            else {
                return;
            };
            let position = point(
                px(position.x - geometry.window_bounds.x),
                px(position.y - geometry.window_bounds.y),
            );
            drop(popup.update(cx, |view, window, cx| {
                view.show_edit_menu_at(position, window, cx);
            }));
        });
    }

    fn complete_popup_open(
        &mut self,
        parent: AnyWindowHandle,
        request_serial: u64,
        expected_open_serial: u32,
        expected_auto_focus: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        if self.pending_request_serial != request_serial
            || self.pending_open_serial != Some(expected_open_serial)
        {
            return;
        }
        let Some(session_entity) = self.session.upgrade() else {
            self.pending_open_serial = None;
            return;
        };

        let open_data = (|| {
            let guard = session_entity.read(cx);
            if !guard.presented() {
                return None;
            }
            let store = guard.store();
            let bar = present_command_bar(store, &guard.layout());
            if !bar.open || bar.open_serial != expected_open_serial {
                return None;
            }
            if bar.automatic_focus != expected_auto_focus
                || bar
                    .automatic_focus
                    .is_some_and(|expected| expected != guard.input_generation())
            {
                return None;
            }
            if !bar.address_only
                && bar.placement == CommandBarPlacement::Attached
                && bar.anchor.or_else(|| guard.address_anchor()).is_none()
            {
                return None;
            }

            let client = guard.window_state().client;
            let geometry = self.measure(guard, &bar, cx);
            let parent_offset =
                guard.parent_offset_in_frame(parent.window_id(), &guard.layout(), client);
            geometry.map(|g| (g, parent_offset))
        })();

        let Some((geometry, (dx, dy))) = open_data else {
            self.pending_open_serial = None;
            return;
        };

        let anchor_rect = Bounds::new(
            point(
                px(geometry.window_bounds.x - dx),
                px(geometry.window_bounds.y - dy),
            ),
            size(px(0.0), px(0.0)),
        );
        let window_size = size(
            px(geometry.window_bounds.width),
            px(geometry.window_bounds.height),
        );
        let popup_options = PopupOptions {
            parent,
            anchor_rect,
            anchor: PopupAnchor::TopLeft,
            gravity: PopupGravity::BottomRight,
            offset: point(px(0.0), px(0.0)),
            constraint_adjustment: PopupConstraintAdjustment::empty(),
            grab: true,
        };

        if let Some(popup) = self.popup {
            self.popup_programmatic_close.set(false);
            let host = Rc::clone(&self.host);
            let reposition = self.visible && self.active_serial == expected_open_serial;
            let shown = popup.update(cx, |view, window, cx| {
                view.prepare_show(
                    geometry,
                    expected_open_serial,
                    self.clipboard_link.clone(),
                    window,
                    cx,
                );
                hidden_popups::show(window, &popup_options, window_size, !reposition, cx);
                if !reposition {
                    host.popup_visibility_changed(window, true);
                    view.prepare_launcher_exit(window, cx);
                }
            });
            if shown.is_ok() {
                self.pending_open_serial = None;
                if !reposition {
                    log::info!(target: "krypton_ui::popup_lifecycle", "command_bar: show reused serial {expected_open_serial}");
                }
                self.visible = true;
                self.active_serial = expected_open_serial;
                self.active_geometry = Some(geometry);
                session_entity.update(cx, |session, cx| {
                    session.store_mut().record_presented_command_bar();
                    Self::show_address_edit_menu(popup, expected_open_serial, geometry, cx);
                });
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
            topmost_direct_composition: true,
            ..Default::default()
        };

        let session_weak = self.session.clone();
        let browser = Rc::clone(&self.browser);
        let programmatic_close = Rc::new(Cell::new(false));
        self.popup_programmatic_close = Rc::clone(&programmatic_close);
        let release_close = Rc::clone(&programmatic_close);
        let allow_close = Rc::new(Cell::new(false));
        self.allow_close = Rc::clone(&allow_close);
        let release_allow = Rc::clone(&allow_close);
        let weak_host_release = cx.weak_entity();

        let clipboard_link = self.clipboard_link.clone();
        let open_task = cx.open_window(options, move |window, cx| {
            let allow_close_should = Rc::clone(&allow_close);
            let session_should_close = session_weak.clone();
            window.on_window_should_close(cx, move |_, cx| {
                if allow_close_should.get() {
                    return true;
                }
                let session_ref = session_should_close.clone();
                cx.defer(move |cx| {
                    drop(session_ref.update(cx, |session, cx| {
                        session.release_text_input(TextInputSurface::Popup, cx);
                        if session.store().command_bar().open_serial == expected_open_serial {
                            session.dismiss_address(cx);
                        }
                    }));
                });
                false
            });
            cx.new(|cx| {
                let view = CommandBarView::new(
                    session_weak.clone(),
                    browser,
                    geometry,
                    expected_open_serial,
                    programmatic_close,
                    clipboard_link,
                    window,
                    cx,
                );
                cx.on_release(move |_, cx| {
                    let was_programmatic = release_close.get();
                    let was_allowed = release_allow.get();
                    drop(weak_host_release.update(cx, |host, _| {
                        if Rc::ptr_eq(&release_close, &host.popup_programmatic_close) {
                            host.popup = None;
                            host.visible = false;
                            host.active_geometry = None;
                        }
                    }));
                    if !was_programmatic && !was_allowed {
                        let session_ref = session_weak.clone();
                        cx.defer(move |cx| {
                            drop(session_ref.update(cx, |session, cx| {
                                session.release_text_input(TextInputSurface::Popup, cx);
                                if session.store().command_bar().open_serial == expected_open_serial
                                {
                                    session.dismiss_address(cx);
                                }
                            }));
                        });
                    }
                })
                .detach();
                view
            })
        });

        let open_request_serial = request_serial;
        let close_gate = Rc::clone(&self.popup_programmatic_close);
        let allow_gate = Rc::clone(&self.allow_close);
        cx.spawn(async move |host, cx| {
            let result = open_task.await;
            drop(host.update(cx, |this, cx| {
                this.finish_open(
                    result,
                    open_request_serial,
                    expected_open_serial,
                    (geometry, popup_options),
                    &close_gate,
                    &allow_gate,
                    cx,
                );
            }));
        })
        .detach();
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "async window-open completion carries request metadata and close gates"
    )]
    fn finish_open(
        &mut self,
        result: gpui::Result<WindowHandle<CommandBarView>>,
        request_serial: u64,
        expected_open_serial: u32,
        (geometry, placement): (CommandBarGeometry, PopupOptions),
        close_gate: &Rc<Cell<bool>>,
        allow_gate: &Rc<Cell<bool>>,
        cx: &mut Context<Self>,
    ) {
        let Some(session_entity) = self.session.upgrade() else {
            if let Ok(popup) = result {
                close_gate.set(true);
                allow_gate.set(true);
                drop(popup.update(cx, |_, window, _| window.remove_window()));
            }
            return;
        };

        let current = self.pending_request_serial == request_serial
            && self.pending_open_serial == Some(expected_open_serial);
        if current {
            self.pending_open_serial = None;
        }
        let still_valid = current && {
            let guard = session_entity.read(cx);
            guard.presented()
                && guard.store().command_bar().open
                && guard.store().command_bar().open_serial == expected_open_serial
        };

        match result {
            Ok(popup) if still_valid => {
                let host = Rc::clone(&self.host);
                let shown = popup.update(cx, |view, window, cx| {
                    view.prepare_show(
                        geometry,
                        expected_open_serial,
                        self.clipboard_link.clone(),
                        window,
                        cx,
                    );
                    window.show_anchored_popup(
                        &placement,
                        size(
                            px(geometry.window_bounds.width),
                            px(geometry.window_bounds.height),
                        ),
                        true,
                    );
                    host.popup_visibility_changed(window, true);
                    view.prepare_launcher_exit(window, cx);
                });
                if shown.is_err() {
                    session_entity.update(cx, ShellSession::dismiss_address);
                    return;
                }
                self.popup = Some(popup);
                self.visible = true;
                log::info!(target: "krypton_ui::popup_lifecycle", "command_bar: show new serial {expected_open_serial}");
                self.active_serial = expected_open_serial;
                self.active_geometry = Some(geometry);
                session_entity.update(cx, |session, cx| {
                    session.store_mut().record_presented_command_bar();
                    Self::show_address_edit_menu(popup, expected_open_serial, geometry, cx);
                });
            }
            Ok(popup) => {
                close_gate.set(true);
                allow_gate.set(true);
                drop(popup.update(cx, |view, window, cx| {
                    view.prepare_hidden(window, cx);
                    window.remove_window();
                }));
            }
            Err(error) if still_valid => {
                log::warn!("command_bar: failed to open popup window: {error:#}");
                cx.defer(move |cx| {
                    session_entity.update(cx, |session, cx| {
                        if session.store().command_bar().open_serial == expected_open_serial {
                            session.dismiss_address(cx);
                        }
                    });
                });
            }
            Err(_) => {}
        }
    }
}
