//! Anchored site permission prompt popup (`permission_prompt.cpp:1-326`).
//!
//! Uses a lazy retained `WindowKind::AnchoredPopup` (`grab: true`) placed with
//! [`place_anchored_popup`]. Ownership lasts until `hide_anchored_popup()`
//! returns.

mod view;

use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Context, Entity, Pixels, Subscription,
    WeakEntity, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions,
    point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, size,
};
use kr_core::{
    core::geometry::Rect,
    layout::popup_layout::{PopupExtent, place_anchored_popup, popup_viewport},
};
use kr_ui::{ActiveTheme as _, tokens::settings::BROWSER_TOOLS};

use crate::chrome::hidden_popups;
use crate::{Browser, DirtySignal, ShellHost, ShellSession};

use self::view::PermissionPromptView;

/// Coordinates the retained anchored permission prompt popup for one
/// [`ShellSession`].
pub(crate) struct PermissionPromptHost {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    host: Rc<dyn ShellHost>,
    popup: Option<WindowHandle<PermissionPromptView>>,
    visible: bool,
    active_request: u64,
    active_revision: u64,
    pending_serial: u64,
    opening: Option<u64>,
    allow_close: Rc<Cell<bool>>,
    _subscriptions: Vec<Subscription>,
}

impl PermissionPromptHost {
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
            active_revision: u64::MAX,
            pending_serial: 0,
            opening: None,
            allow_close: Rc::new(Cell::new(false)),
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.visible
    }

    pub(crate) fn hide(&mut self, cx: &mut App) {
        self.pending_serial = self.pending_serial.wrapping_add(1);
        self.active_request = 0;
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
            view.prepare_hidden(window, cx);
            hidden_popups::hide(window, cx);
            host.popup_visibility_changed(window, false);
            view.play_exit(window, cx);
        });
        if updated.is_err() {
            self.popup = None;
            remove_late_popup(popup, Rc::clone(&self.host), cx);
        }
    }

    pub(crate) fn destroy(&mut self, cx: &mut App) {
        self.pending_serial = self.pending_serial.wrapping_add(1);
        self.active_request = 0;
        self.opening = None;
        self.visible = false;
        let Some(popup) = self.popup.take() else {
            return;
        };
        self.allow_close.set(true);
        drop(popup.update(cx, |view, window, cx| {
            view.prepare_hidden(window, cx);
            window.hide_anchored_popup();
            window.remove_window();
        }));
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            self.destroy(cx);
            return;
        };
        let (presented, prompt_info, client, rtl) = {
            let guard = session_entity.read(cx);
            let perms = guard.store().permissions();
            let info = perms.prompt().map(|prompt| {
                (
                    prompt.id,
                    perms.prompt_revision,
                    prompt.anchor,
                    prompt.requests.len(),
                    !prompt.embedding_origin.is_empty() && prompt.embedding_origin != prompt.origin,
                    !prompt.message.is_empty(),
                )
            });
            (
                guard.presented(),
                info,
                guard.window_state().client,
                guard.store().window().right_to_left,
            )
        };
        let Some((id, revision, anchor, request_count, has_embedding, has_message)) =
            prompt_info.filter(|_| presented && !client.is_empty())
        else {
            self.hide(cx);
            return;
        };
        if (self.visible || self.opening.is_some())
            && self.active_request == id
            && self.active_revision == revision
        {
            return;
        }
        if self.visible && self.active_request != id {
            self.hide(cx);
        }
        self.active_request = id;
        self.active_revision = revision;

        let desired = estimate_prompt_size(
            client,
            request_count,
            has_embedding,
            has_message,
            cx.theme().sizes.menu.border_width,
        );
        let frame = place_anchored_popup(client, anchor, desired, rtl, false);
        if frame.is_empty() {
            self.hide(cx);
            return;
        }

        self.pending_serial = self.pending_serial.wrapping_add(1);
        let serial = self.pending_serial;
        let weak = cx.weak_entity();
        self.host.with_popup_anchor(
            Box::new(move |parent, cx| {
                drop(weak.update(cx, |this, cx| {
                    this.complete_open(parent, serial, id, frame, client, cx);
                }));
            }),
            cx,
        );
    }

    fn complete_open(
        &mut self,
        parent: AnyWindowHandle,
        serial: u64,
        request_id: u64,
        frame: Rect,
        client: Rect,
        cx: &mut Context<Self>,
    ) {
        if self.pending_serial != serial || self.active_request != request_id {
            return;
        }
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let (still_matches, parent_offset) = {
            let guard = session_entity.read(cx);
            let matches = guard.presented()
                && guard
                    .store()
                    .permissions()
                    .prompt()
                    .is_some_and(|p| p.id == request_id);
            let offset = guard.parent_offset_in_frame(parent.window_id(), &guard.layout(), client);
            (matches, offset)
        };
        if !still_matches || frame.is_empty() {
            return;
        }
        let window_size = size(px(frame.width.max(1.0)), px(frame.height.max(1.0)));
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
            grab: true,
        };

        if let Some(popup) = self.popup {
            let host = Rc::clone(&self.host);
            let entering = !self.visible;
            let shown = popup.update(cx, |view, window, cx| {
                view.sync_from_session(frame, window, cx);
                if entering {
                    view.prepare_shown(window, cx);
                }
                hidden_popups::show(window, &popup_options, window_size, true, cx);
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
        let host = Rc::clone(&self.host);
        let view_host = Rc::clone(&host);
        let allow_close = Rc::clone(&self.allow_close);
        self.opening = Some(serial);
        let opened = cx.open_window(options, move |window, cx| {
            cx.new(|cx| {
                PermissionPromptView::new(
                    session_clone,
                    browser,
                    view_host,
                    frame,
                    allow_close,
                    window,
                    cx,
                )
            })
        });
        let weak_self = cx.weak_entity();
        cx.spawn(async move |_, cx: &mut AsyncApp| {
            let opened = opened.await;
            cx.update(|cx| {
                let shown = weak_self
                    .update(cx, |this, cx| {
                        if this.opening != Some(serial) || this.pending_serial != serial {
                            return false;
                        }
                        this.opening = None;
                        let Ok(popup) = &opened else {
                            if let Err(error) = &opened {
                                log::warn!("permission_prompt: failed to open window: {error:#}");
                            }
                            return false;
                        };
                        if !this.session.upgrade().is_some_and(|session| {
                            let session = session.read(cx);
                            session.presented()
                                && session
                                    .store()
                                    .permissions()
                                    .prompt()
                                    .is_some_and(|prompt| prompt.id == request_id)
                        }) {
                            return false;
                        }
                        if popup
                            .update(cx, |view, window, cx| {
                                view.prepare_shown(window, cx);
                                window.show_anchored_popup(&popup_options, window_size, true);
                                host.popup_visibility_changed(window, true);
                            })
                            .is_err()
                        {
                            return false;
                        }
                        this.popup = Some(*popup);
                        this.visible = true;
                        true
                    })
                    .unwrap_or(false);
                if !shown && let Ok(popup) = opened {
                    remove_late_popup(popup, host, cx);
                }
            });
        })
        .detach();
    }
}

fn remove_late_popup(
    popup: WindowHandle<PermissionPromptView>,
    host: Rc<dyn ShellHost>,
    cx: &mut App,
) {
    cx.defer(move |cx| {
        drop(cx.update_window(popup.into(), |_, window, _| {
            window.hide_anchored_popup();
            host.popup_visibility_changed(window, false);
            window.remove_window();
        }));
    });
}

fn estimate_prompt_size(
    client: Rect,
    request_count: usize,
    has_embedding: bool,
    has_message: bool,
    border: Pixels,
) -> PopupExtent {
    let available = popup_viewport(client);
    let width = f32::from(BROWSER_TOOLS.prompt_width).min(available.width);
    let pad = 2.0 * (f32::from(BROWSER_TOOLS.prompt_padding) + f32::from(border));
    let mut height = pad + 56.0 + 3.0 * 44.0 + request_count.max(1) as f32 * 32.0;
    if has_embedding {
        height += 40.0;
    }
    if has_message {
        height += 36.0;
    }
    PopupExtent {
        width,
        height: height.min(available.height),
    }
}
