//! Anchored and right-click menu popup controller (`menu_presenter.cpp`,
//! `app_menu.cpp`, `tab_list_folders.cpp`).
//!
//! Coordinates [`MenuPopupView`] lifetime via [`ShellHost::with_popup_anchor`],
//! GPUI `WindowKind::AnchoredPopup`, [`ShellHost::popup_visibility_changed`],
//! and `ShellSession::menu_signal()` updates.

mod cascade;
mod fit;
mod geometry;
mod live_options;
mod panel;
mod rows;
mod view;

use std::{cell::Cell, num::NonZeroU32, rc::Rc};

use gpui::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, Subscription, WeakEntity,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, point, px,
    size,
};
use kr_core::core::{geometry::Rect, ids::FolderId};

use crate::chrome::hidden_popups;
use crate::{Browser, DirtySignal, ShellHost, ShellSession};

use self::{
    cascade::MenuCascade,
    geometry::{FolderMenuLevel, MenuGeometry, MenuModel, can_add_child_folder},
    view::{MenuPayload, MenuPopupView},
};

/// Active local folder context menu request stored on [`ShellSession`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LocalFolderMenuRequest {
    pub(crate) folder_id: FolderId,
    pub(crate) anchor: Rect,
    pub(crate) icon_anchor: Rect,
    pub(crate) serial: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ActiveMenuKey {
    Browser(NonZeroU32),
    Folder(u32),
}

/// Coordinates opening, refreshing, re-anchoring, hiding, and closing the
/// active menu popup for one [`ShellSession`].
pub(crate) struct MenuHost {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    host: Rc<dyn ShellHost>,
    cascade: Entity<MenuCascade>,
    popup: Option<WindowHandle<MenuPopupView>>,
    visible: bool,
    active_key: Option<ActiveMenuKey>,
    active_anchor: Option<Rect>,
    pending_request_serial: u64,
    pending_open_key: Option<ActiveMenuKey>,
    popup_programmatic_close: Rc<Cell<bool>>,
    allow_close: Rc<Cell<bool>>,
    _subscriptions: Vec<Subscription>,
}

impl MenuHost {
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

        let cascade =
            cx.new(|_| MenuCascade::new(session.clone(), Rc::clone(&browser), Rc::clone(&host)));

        Self {
            session,
            browser,
            host,
            cascade,
            popup: None,
            visible: false,
            active_key: None,
            active_anchor: None,
            pending_request_serial: 0,
            pending_open_key: None,
            popup_programmatic_close: Rc::new(Cell::new(false)),
            allow_close: Rc::new(Cell::new(false)),
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn is_presenting(&self) -> bool {
        self.visible || self.pending_open_key.is_some()
    }

    pub(crate) fn hide(&mut self, cx: &mut App) {
        self.pending_open_key = None;
        self.pending_request_serial = self.pending_request_serial.wrapping_add(1);
        self.active_key = None;
        self.active_anchor = None;

        // Close cascading children deepest-first before hiding the root popup so
        // each `hide_anchored_popup()` returns focus back up the owner chain.
        self.cascade.update(cx, |cascade, cx| {
            cascade.on_root_hiding(cx);
        });

        let Some(popup) = self.popup else {
            self.visible = false;
            return;
        };
        if !self.visible {
            return;
        }
        self.visible = false;
        self.popup_programmatic_close.set(true);
        let host = Rc::clone(&self.host);
        let updated = popup.update(cx, |view, window, cx| {
            view.prepare_hidden(window, cx);
            hidden_popups::hide(window, cx);
            host.popup_visibility_changed(window, false);
            view.play_exit(window, cx);
        });
        if updated.is_err() {
            self.popup = None;
        }
    }

    pub(crate) fn destroy(&mut self, cx: &mut App) {
        self.pending_open_key = None;
        self.pending_request_serial = self.pending_request_serial.wrapping_add(1);
        self.active_key = None;
        self.active_anchor = None;
        self.visible = false;

        self.cascade.update(cx, |cascade, cx| {
            cascade.on_root_destroyed(cx);
        });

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

    pub(crate) fn sync(&mut self, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            self.destroy(cx);
            return;
        };

        let snapshot = {
            let guard = session_entity.read(cx);
            if !guard.presented() {
                None
            } else if let Some(folder_req) = guard.local_folder_menu() {
                guard.store().folders().find(folder_req.folder_id).map(|_| {
                    (
                        ActiveMenuKey::Folder(folder_req.serial),
                        MenuPayload::Folder {
                            serial: folder_req.serial,
                            folder_id: folder_req.folder_id,
                            anchor: folder_req.anchor,
                        },
                    )
                })
            } else if let Some(open) = guard.store().menu()
                && let Some(tree) = open.tree.as_ref()
                && !tree.menus.is_empty()
            {
                let anchor = resolve_live_anchor(guard, open.request.kind, open.request.anchor);
                Some((
                    ActiveMenuKey::Browser(open.request.id),
                    MenuPayload::Browser {
                        request_id: open.request.id,
                        kind: open.request.kind,
                        tree: tree.clone(),
                        full_context: tree.full_context_menu,
                        anchor,
                    },
                ))
            } else {
                None
            }
        };

        let Some((key, payload)) = snapshot else {
            self.hide(cx);
            let session = self.session.clone();
            cx.defer(move |cx| {
                drop(session.update(cx, |session, cx| session.defer_inline_rename(cx)));
            });
            return;
        };

        // Same active menu: refresh in place and re-anchor if its button moved.
        if self.visible
            && let Some(popup) = self.popup
            && self.active_key == Some(key)
        {
            let anchor = payload.anchor();
            let anchor_moved = self.active_anchor.is_some_and(|prev| {
                (prev.x - anchor.x).abs() > 0.5
                    || (prev.y - anchor.y).abs() > 0.5
                    || (prev.width - anchor.width).abs() > 0.5
                    || (prev.height - anchor.height).abs() > 0.5
            });
            self.active_anchor = Some(anchor);
            let mut size_or_anchor_changed = anchor_moved;
            let updated = popup.update(cx, |view, window, cx| {
                if view.refresh_in_place(payload.clone(), window, cx) {
                    size_or_anchor_changed = true;
                }
            });
            let rtl = session_entity.read(cx).store().window().right_to_left;
            self.cascade.update(cx, |cascade, cx| {
                cascade.on_root_refreshed(&payload, rtl, cx);
            });
            if updated.is_err() {
                self.popup = None;
                self.visible = false;
            } else if !size_or_anchor_changed {
                return;
            }
            if updated.is_ok() {
                // Re-show in place when anchor or card extent changed so placement stays aligned.
                let host_weak = cx.weak_entity();
                self.pending_request_serial = self.pending_request_serial.wrapping_add(1);
                let serial = self.pending_request_serial;
                self.host.with_popup_anchor(
                    Box::new(move |parent, cx| {
                        drop(host_weak.update(cx, |this, cx| {
                            if this.pending_request_serial == serial && this.visible {
                                this.reposition_open_popup(parent, key, cx);
                            }
                        }));
                    }),
                    cx,
                );
                return;
            }
        }

        if self.pending_open_key == Some(key) {
            return;
        }

        self.pending_open_key = Some(key);
        self.pending_request_serial = self.pending_request_serial.wrapping_add(1);
        let request_serial = self.pending_request_serial;
        let weak_host = cx.weak_entity();

        self.host.with_popup_anchor(
            Box::new(move |parent, cx| {
                drop(weak_host.update(cx, |this, cx| {
                    this.complete_popup_open(parent, request_serial, key, cx);
                }));
            }),
            cx,
        );
    }

    fn reposition_open_popup(
        &self,
        parent: AnyWindowHandle,
        expected_key: ActiveMenuKey,
        cx: &mut Context<Self>,
    ) {
        let Some(popup) = self.popup else {
            return;
        };
        if self.active_key != Some(expected_key) {
            return;
        }
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let (parent_offset, client, rtl, anchor, kind) = {
            let guard = session_entity.read(cx);
            let client = guard.window_state().client;
            let rtl = guard.store().window().right_to_left;
            let parent_offset =
                guard.parent_offset_in_frame(parent.window_id(), &guard.layout(), client);
            let (anchor, kind) = match expected_key {
                ActiveMenuKey::Browser(id) => match guard.store().menu() {
                    Some(open) if open.request.id == id => (
                        resolve_live_anchor(guard, open.request.kind, open.request.anchor),
                        Some(open.request.kind),
                    ),
                    _ => return,
                },
                ActiveMenuKey::Folder(serial) => match guard.local_folder_menu() {
                    Some(req) if req.serial == serial => (req.anchor, None),
                    _ => return,
                },
            };
            (parent_offset, client, rtl, anchor, kind)
        };
        let host = Rc::clone(&self.host);
        drop(popup.update(cx, |view, window, _| {
            let geometry = view.geometry();
            let options = geometry.popup_options(parent, parent_offset, client, anchor, rtl, kind);
            let window_size = size(
                px(geometry.window_width_dip),
                px(geometry.window_height_dip),
            );
            window.show_anchored_popup(&options, window_size, false);
            view.set_placement(options);
            host.popup_visibility_changed(window, true);
        }));
    }

    fn complete_popup_open(
        &mut self,
        parent: AnyWindowHandle,
        request_serial: u64,
        expected_key: ActiveMenuKey,
        cx: &mut Context<Self>,
    ) {
        if self.pending_request_serial != request_serial
            || self.pending_open_key != Some(expected_key)
        {
            return;
        }
        self.pending_open_key = None;

        let Some(session_entity) = self.session.upgrade() else {
            return;
        };

        let Some((payload, parent_offset, client, rtl)) =
            read_validated_open(&session_entity, expected_key, parent, cx)
        else {
            return;
        };

        let Ok(Some(geometry)) = parent.update(cx, |_, parent_window, cx| {
            let guard = session_entity.read(cx);
            let store = guard.store();
            match &payload {
                MenuPayload::Browser {
                    kind,
                    tree,
                    full_context,
                    ..
                } => Some(MenuGeometry::compute_with_plugin_rows(
                    &MenuModel::Browser {
                        kind: *kind,
                        tree,
                        level: 0,
                        expanded: *full_context || tree.full_context_menu,
                        submenu_header: false,
                    },
                    crate::plugins::mount::menu_slot(*kind)
                        .map_or(0.0, |slot| guard.plugin_slot_height(slot, cx)),
                    parent_window,
                    cx,
                )),
                MenuPayload::Folder { folder_id, .. } => {
                    let folder = store.folders().find(*folder_id)?;
                    let can_add_child = can_add_child_folder(store.folders(), *folder_id);
                    Some(MenuGeometry::compute(
                        &MenuModel::Folder {
                            folder,
                            can_add_child,
                            spaces: store.workspaces().spaces(),
                            level: FolderMenuLevel::Root,
                        },
                        parent_window,
                        cx,
                    ))
                }
            }
        }) else {
            return;
        };

        let anchor = payload.anchor();
        let popup_options = geometry.popup_options(
            parent,
            parent_offset,
            client,
            anchor,
            rtl,
            payload.menu_kind(),
        );
        let window_size = size(
            px(geometry.window_width_dip),
            px(geometry.window_height_dip),
        );

        let chain_generation = self.cascade.update(cx, |cascade, cx| {
            cascade.begin_root_open(expected_key, payload.clone(), rtl, cx)
        });

        if let Some(popup) = self.popup {
            self.popup_programmatic_close.set(false);
            let host = Rc::clone(&self.host);
            let shown = popup.update(cx, |view, window, cx| {
                view.prepare_show(payload.clone(), chain_generation, rtl, geometry, window, cx);
                view.set_placement(popup_options.clone());
                hidden_popups::show(window, &popup_options, window_size, true, cx);
                view.play_entry(window, cx);
                host.popup_visibility_changed(window, true);
            });
            if shown.is_ok() {
                self.visible = true;
                self.active_key = Some(expected_key);
                self.active_anchor = Some(anchor);
                self.cascade.update(cx, |cascade, _| {
                    cascade.attach_root_popup(popup);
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
        let cascade_weak = self.cascade.downgrade();
        let cascade_should_close = self.cascade.downgrade();
        let cascade_release = self.cascade.downgrade();
        let programmatic_close = Rc::new(Cell::new(false));
        self.popup_programmatic_close = Rc::clone(&programmatic_close);
        let release_close = Rc::clone(&programmatic_close);
        let allow_close = Rc::new(Cell::new(false));
        self.allow_close = Rc::clone(&allow_close);
        let release_allow = Rc::clone(&allow_close);
        let weak_host_release = cx.weak_entity();
        let programmatic_close_view = Rc::clone(&programmatic_close);
        let open_task = cx.open_window(options, move |window, cx| {
            let window_id = window.window_handle().window_id();
            let allow_close_should = Rc::clone(&allow_close);
            window.on_window_should_close(cx, move |_, cx| {
                if allow_close_should.get() {
                    return true;
                }
                let cascade_ref = cascade_should_close.clone();
                cx.defer(move |cx| {
                    drop(cascade_ref.update(cx, |cascade, cx| {
                        cascade.dismiss_active(cx);
                    }));
                });
                false
            });

            cx.new(|cx| {
                let mut view = MenuPopupView::new(
                    session_weak.clone(),
                    browser,
                    cascade_weak,
                    payload.clone(),
                    geometry,
                    programmatic_close_view,
                    chain_generation,
                    rtl,
                    window,
                    cx,
                );
                view.set_placement(popup_options);
                cx.on_release(move |_, cx| {
                    let was_programmatic = release_close.get();
                    let was_allowed = release_allow.get();
                    let released_current = weak_host_release
                        .update(cx, |host, _| {
                            if host
                                .popup
                                .is_none_or(|popup| popup.window_id() != window_id)
                            {
                                return false;
                            }
                            host.popup = None;
                            host.visible = false;
                            host.active_key = None;
                            host.active_anchor = None;
                            true
                        })
                        .unwrap_or(false);
                    if released_current {
                        drop(cascade_release.update(cx, |cascade, cx| {
                            cascade.on_root_released(cx);
                        }));
                    }
                    if !was_programmatic && !was_allowed {
                        let session_ref = session_weak.clone();
                        cx.defer(move |cx| {
                            drop(session_ref.update(cx, |session, cx| {
                                dismiss_key(session, expected_key, cx);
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
                    expected_key,
                    anchor,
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
        result: gpui::Result<WindowHandle<MenuPopupView>>,
        request_serial: u64,
        expected_key: ActiveMenuKey,
        anchor: Rect,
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

        let still_valid = self.pending_request_serial == request_serial && {
            let guard = session_entity.read(cx);
            is_key_live(guard, expected_key)
        };

        match result {
            Ok(popup) if still_valid => {
                let shown = popup.update(cx, |view, window, _| {
                    view.place_at_current_size(window, true);
                    self.host.popup_visibility_changed(window, true);
                });
                if shown.is_err() {
                    let session = session_entity;
                    cx.defer(move |cx| {
                        session.update(cx, |session, cx| dismiss_key(session, expected_key, cx));
                    });
                    return;
                }
                self.popup = Some(popup);
                self.visible = true;
                self.active_key = Some(expected_key);
                self.active_anchor = Some(anchor);
                self.cascade.update(cx, |cascade, _| {
                    cascade.attach_root_popup(popup);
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
            Err(error) => {
                log::warn!("menu: failed to open popup window: {error:#}");
                let session_ref = session_entity;
                cx.defer(move |cx| {
                    session_ref.update(cx, |session, cx| {
                        dismiss_key(session, expected_key, cx);
                    });
                });
            }
        }
    }
}

fn resolve_live_anchor(
    session: &ShellSession,
    kind: kr_core::model::menu::MenuKind,
    stored: Rect,
) -> Rect {
    use kr_core::model::menu::MenuKind;
    let anchors = session.menu_anchors();
    match kind {
        MenuKind::App => anchors.app_menu.unwrap_or(stored),
        MenuKind::Security => anchors.security_chip.unwrap_or(stored),
        MenuKind::Workspaces => anchors.workspace.unwrap_or(stored),
        MenuKind::Create => anchors.create.unwrap_or(stored),
        MenuKind::Tab
        | MenuKind::BackHistory
        | MenuKind::ForwardHistory
        | MenuKind::Reload
        | MenuKind::Action
        | MenuKind::Sidebar
        | MenuKind::Space
        | MenuKind::Settings
        | MenuKind::Theme
        | MenuKind::Page
        | MenuKind::Library
        | MenuKind::SiteData
        | MenuKind::SidebarLayout
        | MenuKind::Download
        | MenuKind::LibraryItem
        | MenuKind::QuickWindowSpaces
        | MenuKind::QuickWindowProfiles
        | MenuKind::NewTabContainers
        | MenuKind::NewTab
        | MenuKind::Inbox => stored,
    }
}

fn is_key_live(session: &ShellSession, key: ActiveMenuKey) -> bool {
    if !session.presented() {
        return false;
    }
    match key {
        ActiveMenuKey::Browser(id) => session
            .store()
            .menu()
            .is_some_and(|open| open.request.id == id && open.tree.is_some()),
        ActiveMenuKey::Folder(serial) => session
            .local_folder_menu()
            .is_some_and(|req| req.serial == serial),
    }
}

pub(super) fn dismiss_key(
    session: &mut ShellSession,
    key: ActiveMenuKey,
    cx: &mut Context<ShellSession>,
) {
    match key {
        ActiveMenuKey::Browser(id) => {
            let _ = session.dismiss_menu(id, cx);
        }
        ActiveMenuKey::Folder(serial) => session.dismiss_folder_menu(Some(serial), cx),
    }
}

fn read_validated_open(
    session_entity: &Entity<ShellSession>,
    expected_key: ActiveMenuKey,
    parent: AnyWindowHandle,
    cx: &App,
) -> Option<(MenuPayload, (f32, f32), Rect, bool)> {
    let guard = session_entity.read(cx);
    if !guard.presented() {
        return None;
    }
    let client = guard.window_state().client;
    let rtl = guard.store().window().right_to_left;
    let parent_offset = guard.parent_offset_in_frame(parent.window_id(), &guard.layout(), client);

    let payload = match expected_key {
        ActiveMenuKey::Browser(id) => {
            let open = guard.store().menu()?;
            if open.request.id != id {
                return None;
            }
            let tree = open.tree.as_ref()?;
            if tree.menus.is_empty() {
                return None;
            }
            let anchor = resolve_live_anchor(guard, open.request.kind, open.request.anchor);
            MenuPayload::Browser {
                request_id: id,
                kind: open.request.kind,
                tree: tree.clone(),
                full_context: tree.full_context_menu,
                anchor,
            }
        }
        ActiveMenuKey::Folder(serial) => {
            let req = guard.local_folder_menu()?;
            if req.serial != serial {
                return None;
            }
            let _folder = guard.store().folders().find(req.folder_id)?;
            MenuPayload::Folder {
                serial,
                folder_id: req.folder_id,
                anchor: req.anchor,
            }
        }
    };

    Some((payload, parent_offset, client, rtl))
}
