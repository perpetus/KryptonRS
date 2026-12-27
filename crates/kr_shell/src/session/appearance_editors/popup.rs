//! Lazy, generation-checked owned editor panels.

mod boost;
mod field;
mod focus;
mod theme;
mod workspace;

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, Bounds, Context, Entity, Subscription, WeakEntity, div, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, size,
};
use kr_core::{
    core::geometry::{Point, Rect},
    presentation::{boost::place_boost_editor, theme_editor::place_theme_editor},
};
use kr_ui::{ActiveTheme as _, tokens::boost_editor as boost_tokens};

use crate::{
    DirtySignal, ShellHost, ShellSession,
    workspace::popup::{
        FlyoutAfterOpenHook, FlyoutContentBuilder, FlyoutDismissCallback, FlyoutGeometry,
        FlyoutWindowController, dialog_extent,
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum EditorKey {
    Theme(u64),
    Boost(u32),
    Workspace(u32),
}

impl EditorKey {
    fn current(session: &ShellSession) -> Option<Self> {
        if !session.presented() {
            return None;
        }
        let store = session.store();
        if let Some(theme) = store.theme_editor() {
            return Some(Self::Theme(theme.generation));
        }
        let boost = store.boost_editor();
        if boost.open && !boost.picking {
            return Some(Self::Boost(boost.draft.serial));
        }
        let workspace = store.workspace_editor();
        (workspace.open && workspace.sidebar_creation.is_none())
            .then_some(Self::Workspace(workspace.serial))
    }

    const fn boost_serial(self) -> Option<u32> {
        match self {
            Self::Boost(serial) => Some(serial),
            Self::Theme(_) | Self::Workspace(_) => None,
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Theme(_) => "theme editor",
            Self::Boost(_) => "boost editor",
            Self::Workspace(_) => "workspace editor",
        }
    }

    fn close(self, session: &mut ShellSession, cx: &mut Context<ShellSession>) {
        if Self::current(session) != Some(self) {
            return;
        }
        match self {
            Self::Theme(_) => session.finish_theme_editor(cx),
            Self::Boost(_) => session.dismiss_boost_editor(cx),
            Self::Workspace(_) => session.dismiss_workspace_editor_from_view(false, cx),
        }
    }
}

pub(crate) struct AppearanceHost {
    session: WeakEntity<ShellSession>,
    host: Rc<dyn ShellHost>,
    popup: FlyoutWindowController,
    /// The Space editor, which covers the window as a dialog.
    dialog: FlyoutWindowController,
    /// The client area the open dialog covers.
    covered: Rect,
    key: Option<EditorKey>,
    workspace: Option<(u32, Entity<workspace::WorkspaceDialog>)>,
    theme: Option<Entity<theme::ThemeEditor>>,
    boost: Option<WeakEntity<boost::BoostEditor>>,
    /// Where the user dragged the Boost editor, kept for that draft only.
    boost_position: Option<(u32, Point)>,
    _signal: Subscription,
}

/// What a header drag needs to re-place the open Boost editor.
#[derive(Clone, Copy)]
struct BoostFrame {
    key: EditorKey,
    client: Rect,
    /// The parent window's origin in client coordinates.
    offset: (f32, f32),
}

impl AppearanceHost {
    pub(in crate::session) fn new(
        session: WeakEntity<ShellSession>,
        host: Rc<dyn ShellHost>,
        signal: &Entity<DirtySignal>,
        cx: &mut Context<Self>,
    ) -> Self {
        let popup =
            FlyoutWindowController::new(session.clone(), Rc::clone(&host)).with_arrow_exit();
        let dialog = FlyoutWindowController::new(session.clone(), Rc::clone(&host));
        let subscription = cx.observe(signal, |host, _, cx| host.sync(cx));
        Self {
            session,
            host,
            popup,
            dialog,
            covered: Rect::default(),
            key: None,
            workspace: None,
            theme: None,
            boost: None,
            boost_position: None,
            _signal: subscription,
        }
    }

    /// Moves the Boost editor as its header is dragged (`ApplyPlacement`):
    /// the dragged origin is kept, and the panel stays inside the client area.
    fn move_boost(&mut self, frame: BoostFrame, target: Point, origin: &Cell<Point>, cx: &mut App) {
        let EditorKey::Boost(serial) = frame.key else {
            return;
        };
        if self.key != Some(frame.key) {
            return;
        }
        self.boost_position = Some((serial, target));
        let panel = place_boost_editor(frame.client, Some(target));
        origin.set(Point {
            x: panel.x,
            y: panel.y,
        });
        self.popup.move_anchor(
            Bounds::new(
                point(px(panel.x - frame.offset.0), px(panel.y - frame.offset.1)),
                size(px(0.0), px(0.0)),
            ),
            cx,
        );
    }

    pub(in crate::session) fn destroy(&mut self, cx: &mut App) {
        self.key = None;
        self.theme = None;
        if let Some((_, workspace)) = self.workspace.take() {
            workspace.update(cx, |view, cx| view.close_child(cx));
        }
        self.close_boost_child(cx);
        self.popup.destroy(cx);
        self.dialog.destroy(cx);
    }

    fn close_boost_child(&mut self, cx: &mut App) {
        if let Some(view) = self.boost.take() {
            drop(view.update(cx, boost::BoostEditor::close_child));
        }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let workspace_serial = self.session.upgrade().and_then(|session| {
            let editor = session.read(cx).store().workspace_editor();
            (editor.open && editor.sidebar_creation.is_none()).then_some(editor.serial)
        });
        if self
            .workspace
            .as_ref()
            .is_some_and(|(serial, _)| workspace_serial != Some(*serial))
            && let Some((_, workspace)) = self.workspace.take()
        {
            workspace.update(cx, |view, cx| view.close_child(cx));
        }
        let key = self
            .session
            .upgrade()
            .and_then(|session| EditorKey::current(session.read(cx)));
        if self.key == key {
            if let Some(key @ EditorKey::Workspace(_)) = key
                && self.dialog.is_shown()
                && self.client(cx) != Some(self.covered)
            {
                self.request_open(key, cx);
            }
            return;
        }
        if let Some(serial) = self.key.and_then(EditorKey::boost_serial) {
            log::info!(target: "krypton_ui::popup_lifecycle", "boost: serial {serial} presentation retired");
        }
        self.key = key;
        self.theme = None;
        self.close_boost_child(cx);
        self.popup.hide(cx);
        self.dialog.hide(cx);
        let Some(key) = key else {
            return;
        };
        if let Some(serial) = key.boost_serial() {
            log::info!(target: "krypton_ui::popup_lifecycle", "boost: serial {serial} requesting popup anchor");
        }
        self.request_open(key, cx);
    }

    fn client(&self, cx: &App) -> Option<Rect> {
        let session = self.session.upgrade()?;
        Some(session.read(cx).window_state().client)
    }

    fn request_open(&self, key: EditorKey, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        self.host.with_popup_anchor(
            Box::new(move |parent, cx| {
                drop(weak.update(cx, |host, cx| host.open(parent, key, cx)));
            }),
            cx,
        );
    }

    /// Opens the Space editor over the whole window, or fits it to a new size.
    fn open_workspace(&mut self, parent: AnyWindowHandle, serial: u32, cx: &mut Context<Self>) {
        let key = EditorKey::Workspace(serial);
        let Some(entity) = self.session.upgrade() else {
            return;
        };
        let session = entity.read(cx);
        let client = session.window_state().client;
        let rtl = session.store().window().right_to_left;
        let fallback =
            session.parent_offset_in_frame(parent.window_id(), &session.layout(), client);
        let offset = self
            .host
            .popup_parent_origin(parent, cx)
            .unwrap_or(fallback);
        let extent = dialog_extent(client.width, client.height);
        let area = Bounds::new(
            point(px(client.x - offset.0), px(client.y - offset.1)),
            extent,
        );
        self.covered = client;
        if self.dialog.is_shown() {
            self.dialog.cover(area, cx);
            return;
        }
        let geometry = parent.update(cx, |_, window, _| {
            FlyoutGeometry::covering(extent, window.scale_factor())
        });
        let Ok(geometry) = geometry.map_err(|error| {
            log::warn!("editors: anchor window gone for the workspace editor: {error:#}");
        }) else {
            drop(
                self.session
                    .update(cx, |session, cx| key.close(session, cx)),
            );
            return;
        };
        let (_, view) = self.workspace.get_or_insert_with(|| {
            let session = self.session.clone();
            let host = Rc::clone(&self.host);
            (
                serial,
                cx.new(|cx| workspace::WorkspaceDialog::new(session, host, cx)),
            )
        });
        let focus = view.downgrade();
        let view = view.clone();
        let session = self.session.clone();
        let after_open: FlyoutAfterOpenHook = Rc::new(move |popup, window, cx| {
            crate::settings::dropdown::install(window, session.clone(), cx);
            popup.set_text_input_active(true);
            let view = focus.clone();
            window.on_next_frame(move |window, cx| {
                if window.is_window_active()
                    && let Some(view) = view.upgrade()
                {
                    view.update(cx, |view, cx| view.focus(window, cx));
                }
            });
        });
        let session = self.session.clone();
        self.dialog.open_placed(
            PopupOptions {
                parent,
                anchor_rect: area,
                anchor: PopupAnchor::TopLeft,
                gravity: PopupGravity::BottomRight,
                constraint_adjustment: PopupConstraintAdjustment::empty(),
                offset: point(px(0.0), px(0.0)),
                grab: true,
            },
            rtl,
            geometry,
            Rc::new(move |_, _| view.clone().into_any_element()),
            Rc::new(move |cx| {
                drop(session.update(cx, |session, cx| key.close(session, cx)));
            }),
            Some(after_open),
            None,
            cx,
        );
    }

    fn open(&mut self, parent: AnyWindowHandle, key: EditorKey, cx: &mut Context<Self>) {
        let boost_serial = key.boost_serial();
        if self.key != Some(key) {
            log::info!(target: "krypton_ui::popup_lifecycle", "editors: skipped opening stale {} serial {boost_serial:?}", key.name());
            return;
        }
        let Some(entity) = self.session.upgrade() else {
            return;
        };
        let session = entity.read(cx);
        if EditorKey::current(session) != Some(key) {
            log::info!(target: "krypton_ui::popup_lifecycle", "editors: {} serial {boost_serial:?} closed before its popup opened", key.name());
            return;
        }
        if let EditorKey::Workspace(serial) = key {
            self.open_workspace(parent, serial, cx);
            return;
        }
        let client = session.window_state().client;
        let layout = session.layout();
        let offset = session.parent_offset_in_frame(parent.window_id(), &layout, client);
        let rtl = session.store().window().right_to_left;
        let signal = session.editors_signal();
        // The theme editor sits beside the sidebar at the top of the client
        // area, as tall as its content allows (`PlaceThemeEditor`).
        let theme_area = place_theme_editor(
            client,
            layout.sidebar,
            client.height,
            layout.sidebar_on_right,
        );
        // The Boost editor sits at the client's right edge, vertically
        // centred, or where its header was dragged (`PlaceBoostEditor`).
        let boost_panel = place_boost_editor(
            client,
            self.boost_position
                .filter(|(serial, _)| key == EditorKey::Boost(*serial))
                .map(|(_, position)| position),
        );
        let (anchor, width, height) = match key {
            EditorKey::Theme(_) => (
                Rect {
                    width: 0.0,
                    height: 0.0,
                    ..theme_area
                },
                theme_area.width,
                theme::ThemeEditor::content_height(theme_area.width).min(theme_area.height),
            ),
            EditorKey::Boost(_) => (
                Rect {
                    width: 0.0,
                    height: 0.0,
                    ..boost_panel
                },
                boost_panel.width,
                boost_panel.height,
            ),
            EditorKey::Workspace(_) => return,
        };
        let width = width.min(client.width);
        let height = height.min(client.height);
        if width <= 0.0 || height <= 0.0 {
            log::info!(target: "krypton_ui::popup_lifecycle", "editors: no room to show {} serial {boost_serial:?}", key.name());
            drop(
                self.session
                    .update(cx, |session, cx| key.close(session, cx)),
            );
            return;
        }
        let theme = session.resolved_theme(cx);
        let radius = f32::from(if matches!(key, EditorKey::Boost(_)) {
            theme.corner(|corners| corners.popover, boost_tokens::RADIUS)
        } else {
            theme.resolve_radius(cx.theme().sizes.menu.radius)
        });
        let border = f32::from(cx.theme().sizes.menu.border_width);
        let Ok(geometry) = parent.update(cx, |_, window, cx| {
            FlyoutGeometry::compute(width, height, radius, border, window, cx)
        }) else {
            log::info!(target: "krypton_ui::popup_lifecycle", "editors: anchor window gone for {} serial {boost_serial:?}", key.name());
            drop(
                self.session
                    .update(cx, |session, cx| key.close(session, cx)),
            );
            return;
        };
        let mut boost_view = None;
        let content: FlyoutContentBuilder = match key {
            EditorKey::Theme(_) => {
                let session = self.session.clone();
                let view = cx.new(|cx| theme::ThemeEditor::new(session, key, width, &signal, cx));
                self.theme = Some(view.clone());
                Rc::new(move |_, _| div().size_full().child(view.clone()).into_any_element())
            }
            EditorKey::Boost(_) => {
                let session = self.session.clone();
                let weak = cx.weak_entity();
                let frame = BoostFrame {
                    key,
                    client,
                    offset,
                };
                let origin = Rc::new(Cell::new(Point {
                    x: boost_panel.x,
                    y: boost_panel.y,
                }));
                let place: boost::PlacePanel = {
                    let origin = Rc::clone(&origin);
                    Rc::new(move |target, cx: &mut App| {
                        drop(weak.update(cx, |host, cx| {
                            host.move_boost(frame, target, &origin, cx);
                        }));
                    })
                };
                let view = cx.new(|cx| boost::BoostEditor::new(session, key, origin, place, cx));
                boost_view = Some(view.downgrade());
                self.boost.clone_from(&boost_view);
                Rc::new(move |_, _| div().size_full().child(view.clone()).into_any_element())
            }
            EditorKey::Workspace(_) => return,
        };
        let session = self.session.clone();
        let dismiss: FlyoutDismissCallback = Rc::new(move |cx| {
            log::info!(target: "krypton_ui::popup_lifecycle", "editors: {} serial {boost_serial:?} popup asked to close", key.name());
            drop(session.update(cx, |session, cx| key.close(session, cx)));
        });
        let session = self.session.clone();
        let focus_theme = self
            .theme
            .as_ref()
            .filter(|_| matches!(key, EditorKey::Theme(_)))
            .map(Entity::downgrade);
        let after_open: FlyoutAfterOpenHook = Rc::new(move |popup, window, cx| {
            crate::settings::dropdown::install(window, session.clone(), cx);
            if let Some(view) = &focus_theme {
                // The native editor fades its content in and focuses the board.
                let view = view.clone();
                window.on_next_frame(move |window, cx| {
                    if window.is_window_active()
                        && let Some(view) = view.upgrade()
                    {
                        let board = view.read(cx).board_focus();
                        board.focus(window, cx);
                    }
                });
            } else if let Some(view) = &boost_view {
                // The native panel opens in place without an entrance, keeps
                // its own fill, and closes sections before itself on Escape.
                if session.upgrade().is_some_and(|session| {
                    session.read(cx).host().interaction_generation().is_some()
                }) {
                    popup.dismiss_on_outside_press();
                }
                log::info!(target: "krypton_ui::popup_lifecycle", "boost: preparing popup for serial {boost_serial:?}");
                popup.set_solid_fill(boost::surface_fill);
                popup.set_text_input_active(true);
                let close = view.clone();
                window.on_next_frame(move |window, cx| {
                    if window.is_window_active()
                        && let Some(view) = close.upgrade()
                    {
                        view.update(cx, |view, cx| view.focus_close(window, cx));
                    }
                });
                let view = view.clone();
                popup.set_on_escape(Some(Rc::new(move |cx| {
                    drop(view.update(cx, boost::BoostEditor::escape));
                })));
            } else {
                popup.start_arrow_entrance(window, rtl, cx);
            }
        });
        let mut placement = geometry.popup_options(
            parent,
            Rect {
                x: anchor.x - offset.0,
                y: anchor.y - offset.1,
                ..anchor
            },
            rtl,
        );
        placement.anchor = PopupAnchor::TopLeft;
        placement.gravity = PopupGravity::BottomRight;
        placement.offset = point(
            -geometry.shadow_insets.left_dip(),
            -geometry.shadow_insets.top_dip(),
        );
        placement.constraint_adjustment =
            PopupConstraintAdjustment::SLIDE_X | PopupConstraintAdjustment::SLIDE_Y;
        self.popup.open_placed(
            placement,
            rtl,
            geometry,
            content,
            dismiss,
            Some(after_open),
            boost_serial,
            cx,
        );
    }
}
