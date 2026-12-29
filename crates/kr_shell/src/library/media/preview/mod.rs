//! One of the section's files shown large over the browser window.

mod file;
mod header;
mod morph;
mod view;

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, Bounds, Context, Entity, Subscription, WeakEntity, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px,
};
use kr_core::{
    core::{geometry::Rect, ids::LibraryItemId},
    layout::media_preview::media_preview_layout,
    metrics::media_preview::MAX_PICTURE_PIXELS,
    model::library::{LibraryCommand, LibrarySection},
};

use super::{MediaSection, places::GridPlaces};
use crate::{
    ShellHost, ShellSession,
    workspace::popup::{
        Cover, FlyoutAfterOpenHook, FlyoutGeometry, FlyoutWindowController, dialog_extent,
    },
};
use view::PreviewView;

/// Opens and closes the preview's window with the store's open file.
pub(super) struct MediaPreviewHost {
    session: WeakEntity<ShellSession>,
    host: Rc<dyn ShellHost>,
    places: Rc<GridPlaces>,
    popup: FlyoutWindowController,
    view: Entity<PreviewView>,
    /// The part of the frame that the open preview covers.
    area: Option<Rect>,
    menu_open: bool,
    /// Follows the window's size while the preview is open.
    follows: Option<Subscription>,
    _menu: Option<Subscription>,
}

impl MediaPreviewHost {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        host: Rc<dyn ShellHost>,
        places: Rc<GridPlaces>,
        grid: WeakEntity<MediaSection>,
        cx: &mut Context<Self>,
    ) -> Self {
        let weak = cx.weak_entity();
        let popup = FlyoutWindowController::new(session.clone(), Rc::clone(&host)).with_failure(
            Rc::new(move |cx| drop(weak.update(cx, |host, cx| host.give_up(cx)))),
        );
        let view = {
            let session = session.clone();
            let places = Rc::clone(&places);
            cx.new(|cx| PreviewView::new(session, places, grid, cx))
        };
        let menu = session.upgrade().map(|session| {
            let signal = session.read(cx).menu_signal();
            cx.observe(&signal, |host, _, cx| host.menu_changed(cx))
        });
        Self {
            session,
            host,
            places,
            popup,
            view,
            area: None,
            menu_open: false,
            follows: None,
            _menu: menu,
        }
    }

    pub(super) fn destroy(&mut self, cx: &mut App) {
        self.area = None;
        self.follows = None;
        self.popup.destroy(cx);
    }

    pub(super) fn sync(&mut self, cx: &mut Context<Self>) {
        let Some(entity) = self.session.upgrade() else {
            return;
        };
        let session = entity.read(cx);
        let client = session.window_state().client;
        let Some(preview) = session
            .store()
            .library()
            .media_preview
            .filter(|_| session.presented() && client.width > 0.0 && client.height > 0.0)
        else {
            self.close(cx);
            return;
        };
        let previous = self.area.replace(client);
        if previous.is_none() {
            self.follows = Some(cx.observe(&entity, |host, _, cx| host.sync(cx)));
            self.view.update(cx, PreviewView::start);
        }
        let pixels = self.picture_pixels(client);
        self.view
            .update(cx, |view, cx| view.show(preview, client, cx));
        entity.update(cx, |session, cx| {
            session.set_media_preview_file(Some(preview.item), pixels, cx);
        });
        if previous != Some(client) {
            self.request_place(cx);
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.area.take().is_none() {
            return;
        }
        self.follows = None;
        let presented = self
            .session
            .upgrade()
            .is_some_and(|session| session.read(cx).presented());
        // The window asks the view how long to stay, so the view goes first.
        let animate = presented && self.popup.is_shown();
        self.view.update(cx, |view, cx| view.close(animate, cx));
        self.popup.hide(cx);
    }

    /// The most pixels that a picture can use in the preview.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the sides are limited to MAX_PICTURE_PIXELS first"
    )]
    fn picture_pixels(&self, client: Rect) -> (i32, i32) {
        let room = media_preview_layout(client.width, client.height).picture;
        let pixels = |side: f32| {
            (side.max(1.0) * self.places.scale())
                .ceil()
                .min(MAX_PICTURE_PIXELS as f32) as i32
        };
        (pixels(room.width), pixels(room.height))
    }

    /// Opens the file in its own app when no window can show it here.
    fn give_up(&self, cx: &mut Context<Self>) {
        let session = self.session.clone();
        cx.defer(move |cx| {
            let _closed = session.update(cx, |session, cx| {
                let open = session.store().library().media_preview;
                session.close_media_preview(cx);
                if let Some(preview) = open {
                    open_file(session, preview.item, cx);
                }
            });
        });
    }

    /// The menu had the keyboard while it was open.
    fn menu_changed(&mut self, cx: &mut Context<Self>) {
        let open = self
            .session
            .upgrade()
            .is_some_and(|session| session.read(cx).store().menu().is_some());
        let closed = std::mem::replace(&mut self.menu_open, open) && !open;
        if closed && self.area.is_some() && self.popup.is_shown() {
            self.view.update(cx, PreviewView::request_focus);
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

    /// Opens the window over the browser window, or fits the open one to it.
    fn place(&self, parent: AnyWindowHandle, cx: &mut Context<Self>) {
        let Some((client, entity)) = self.area.zip(self.session.upgrade()) else {
            return;
        };
        let session = entity.read(cx);
        let rtl = session.store().window().right_to_left;
        let fallback =
            session.parent_offset_in_frame(parent.window_id(), &session.layout(), client);
        let origin = self
            .host
            .popup_parent_origin(parent, cx)
            .unwrap_or(fallback);
        let area = Bounds::new(
            point(px(client.x - origin.0), px(client.y - origin.1)),
            dialog_extent(client.width, client.height),
        );
        if self.popup.is_shown() {
            self.popup.cover(parent, area, cx);
            return;
        }
        let geometry = parent.update(cx, |_, window, _| {
            FlyoutGeometry::covering(area.size, window.scale_factor())
        });
        let Ok(geometry) = geometry else {
            self.give_up(cx);
            return;
        };
        let session = self.session.clone();
        let view = self.view.clone();
        self.popup.open_placed(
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
                drop(session.update(cx, ShellSession::close_media_preview));
            }),
            Some(after_open(&self.view)),
            None,
            cx,
        );
    }
}

fn after_open(view: &Entity<PreviewView>) -> FlyoutAfterOpenHook {
    let view = view.clone();
    Rc::new(move |popup, window, cx| {
        popup.set_cover(Cover::Modal);
        let exit = view.clone();
        popup.draw_own_motion(Rc::new(move |cx| exit.read(cx).exit()));
        view.read(cx).focus().clone().focus(window, cx);
    })
}

fn open_file(session: &mut ShellSession, file: LibraryItemId, cx: &mut Context<ShellSession>) {
    session.run_library_command(LibrarySection::Media, Some(file), LibraryCommand::Open, cx);
}
