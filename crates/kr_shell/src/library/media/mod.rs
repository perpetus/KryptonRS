//! Files from the user's folders as a grid, or the card that asks first.

mod file_drag;
mod opt_in;
mod places;
mod preview;
mod tile;

use std::{ops::Range, rc::Rc, sync::Arc};

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, Context, Entity, Pixels, Render, RenderImage, Role,
    SharedString, Subscription, WeakEntity, Window, div, px, uniform_list,
};
use kr_core::{
    core::ids::{ImageId, LibraryItemId},
    model::{
        library::{LibraryItemFlag, LibrarySection},
        ui_text::library::LibraryText,
    },
    presentation::library::sections::LibraryRows,
};
use kr_ui::{
    ActiveTheme as _, Sprite, SpriteIcon,
    tokens::{
        library::LIBRARY,
        library_panel::{LIBRARY_DETAIL, LIBRARY_LIST, PANEL_EASE},
    },
};

use super::{
    colors::LibraryColors,
    media_pulse::{MediaPulse, PulseSurfaces},
    search::{SearchEvent, SearchHeader},
};
use crate::{ShellSession, library_calendar, session::library::now_unix_seconds};
use places::GridPlaces;
use preview::MediaPreviewHost;
use tile::{MediaTile, TileFace};

/// A file as the browser published it.
struct Tile {
    id: LibraryItemId,
    title: SharedString,
    path: SharedString,
    image: Option<ImageId>,
    video: bool,
    file: bool,
}

/// Keeps a tile's view while it is on screen. The grid doesn't watch the view,
/// so that a tile redraws alone.
struct HeldTile(Entity<MediaTile>);

pub(super) struct MediaSection {
    session: WeakEntity<ShellSession>,
    header: Entity<SearchHeader>,
    places: Rc<GridPlaces>,
    preview: Option<Entity<MediaPreviewHost>>,
    rows: LibraryRows,
    tiles: Vec<Tile>,
    revision: Option<u64>,
    sprite: Entity<SpriteIcon>,
    pulse: MediaPulse,
    _subscriptions: Vec<Subscription>,
}

fn text(key: LibraryText) -> SharedString {
    kr_i18n::text(key.fluent_id())
}

impl MediaSection {
    pub(super) fn new(session: WeakEntity<ShellSession>, cx: &mut Context<Self>) -> Self {
        let header = cx.new(|cx| SearchHeader::new(session.clone(), LibrarySection::Media, cx));
        let mut subscriptions = vec![
            cx.subscribe(&header, |this, _, event, cx| match event {
                SearchEvent::FiltersToggled => cx.notify(),
                SearchEvent::Dismiss => this.update_session(cx, ShellSession::dismiss_library),
            }),
            cx.on_release(|this, cx| {
                if let Some(preview) = &this.preview {
                    preview.update(cx, |preview, cx| preview.destroy(cx));
                }
            }),
        ];
        let surfaces = session
            .upgrade()
            .map_or_else(PulseSurfaces::default, |session| {
                session.read(cx).library_pulse_surfaces()
            });
        if let Some(session) = session.upgrade() {
            let signal = session.read(cx).library_signal();
            subscriptions.push(cx.observe(&signal, |this, _, cx| {
                this.sync_preview(cx);
                cx.notify();
            }));
        }
        Self {
            session,
            header,
            places: Rc::default(),
            preview: None,
            rows: LibraryRows::default(),
            tiles: Vec::new(),
            revision: None,
            sprite: cx.new(|_| SpriteIcon::new(Sprite::Media, LIBRARY.opt_in_icon_size)),
            pulse: MediaPulse::new(surfaces),
            _subscriptions: subscriptions,
        }
    }

    fn update_session(
        &self,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut ShellSession, &mut Context<ShellSession>) + 'static,
    ) {
        let session = self.session.clone();
        cx.defer(move |cx| {
            let _closed = session.update(cx, update);
        });
    }

    /// Opens, changes or closes the large preview.
    fn sync_preview(&mut self, cx: &mut Context<Self>) {
        if self.preview.is_none() {
            let Some(session) = self.session.upgrade() else {
                return;
            };
            let session = session.read(cx);
            if session.store().library().media_preview.is_none() {
                return;
            }
            let host = Rc::clone(session.host());
            let places = Rc::clone(&self.places);
            let grid = cx.weak_entity();
            let session = self.session.clone();
            self.preview =
                Some(cx.new(|cx| MediaPreviewHost::new(session, host, places, grid, cx)));
        }
        if let Some(preview) = &self.preview {
            preview.update(cx, MediaPreviewHost::sync);
        }
    }

    /// Stops the placeholders once the card is off screen.
    pub(super) fn hide(&mut self, window: &Window) {
        self.pulse.stop(window);
    }

    pub(super) const fn pulse_mut(&mut self) -> &mut MediaPulse {
        &mut self.pulse
    }

    /// Focuses the search field. Returns `false` while there is none.
    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let shown = !self.rows.media_opt_in && self.revision.is_some();
        if shown {
            self.header
                .update(cx, |header, cx| header.focus(window, cx));
        }
        shown
    }

    pub(super) fn escape(&mut self, cx: &mut Context<Self>) -> bool {
        self.header.update(cx, SearchHeader::escape)
    }

    fn sync(&mut self, session: &ShellSession, cx: &Context<Self>) {
        let library = session.store().library();
        if !library.open
            || library.section != LibrarySection::Media
            || self.revision == Some(library.revision)
        {
            return;
        }
        let Some(calendar) = library_calendar(cx) else {
            return;
        };
        self.revision = Some(library.revision);
        self.rows.rebuild(library, calendar, now_unix_seconds());
        self.tiles.clear();
        self.tiles.extend(self.rows.tiles(library).map(|item| Tile {
            id: item.id,
            title: item.title.clone().into(),
            path: item.file_path.clone().into(),
            image: item.image,
            video: item.flags.has(LibraryItemFlag::Video),
            file: item.flags.has(LibraryItemFlag::File),
        }));
        self.places.set_files(self.tiles.iter().map(|tile| tile.id));
    }

    /// The rows of the grid that are on screen.
    fn render_rows(
        &self,
        rows: Range<usize>,
        side: Pixels,
        colors: LibraryColors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::Div> {
        let Some(session) = self.session.upgrade() else {
            return Vec::new();
        };
        let columns = LIBRARY_DETAIL.media_columns;
        // The list measures its first row before it knows which ones it shows.
        let measures = rows == (0..1) && self.tiles.len() > columns;
        if !measures {
            self.places.set_size(side, window.scale_factor());
            self.places.set_rows(rows.clone());
            self.report_files(&session, cx);
        }
        rows.map(|row| {
            let first = row * columns;
            div()
                .flex()
                .gap(LIBRARY.grid_gap)
                .px(LIBRARY.grid_padding)
                .py(LIBRARY.grid_gap / 2.0)
                .children(self.tiles.iter().enumerate().skip(first).take(columns).map(
                    |(index, tile)| {
                        let picture = tile
                            .image
                            .and_then(|image| session.read(cx).resolve_image(image));
                        let face = self.face(tile, index, picture, side, colors);
                        self.render_tile(face, window, cx)
                    },
                ))
        })
        .collect()
    }

    fn face(
        &self,
        tile: &Tile,
        index: usize,
        picture: Option<Arc<RenderImage>>,
        side: Pixels,
        colors: LibraryColors,
    ) -> TileFace {
        TileFace {
            id: tile.id,
            title: tile.title.clone(),
            path: tile.path.clone(),
            picture,
            video: tile.video,
            file: tile.file,
            lifted: self.places.lifted() == Some(tile.id),
            index,
            count: self.tiles.len(),
            side,
            colors,
        }
    }

    fn render_tile(
        &self,
        face: TileFace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<MediaTile> {
        let held = window.use_keyed_state(("library-media", face.id.get()), cx, |_, cx| {
            let session = self.session.clone();
            let face = face.clone();
            HeldTile(cx.new(|_| MediaTile::new(session, face)))
        });
        let tile = held.read(cx).0.clone();
        tile.update(cx, |tile, _| tile.set_face(face));
        tile
    }

    /// Asks the browser for the pictures of the files on screen.
    fn report_files(&self, session: &Entity<ShellSession>, cx: &mut Context<Self>) {
        let pixels = self.places.pixels();
        let known = self
            .places
            .with_visible(|files| session.read(cx).reports_media_files(files, pixels));
        if known {
            return;
        }
        let files = self.places.with_visible(|files| files.collect::<Vec<_>>());
        self.update_session(cx, move |session, cx| {
            session.set_media_files(files, pixels, cx);
        });
    }

    fn render_grid(&self, colors: LibraryColors, width: Pixels, cx: &Context<Self>) -> AnyElement {
        let columns = LIBRARY_DETAIL.media_columns;
        let gaps = LIBRARY.grid_gap * (columns.saturating_sub(1)) as f32;
        let side = (width - (LIBRARY_LIST.list_padding + LIBRARY.grid_padding) * 2.0 - gaps)
            / columns as f32;
        uniform_list(
            "library-media-grid",
            self.tiles.len().div_ceil(columns),
            cx.processor(move |this, range: Range<usize>, window, cx| {
                this.render_rows(range, side, colors, window, cx)
            }),
        )
        .track_scroll(&self.places.scroll)
        .size_full()
        .into_any_element()
    }
}

impl Render for MediaSection {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(entity) = self.session.upgrade() else {
            return div().into_any_element();
        };
        let session = entity.read(cx);
        let colors = LibraryColors::resolve(session, cx);
        let width = px(session.library_layout().content_width);
        self.sync(session, cx);
        if self.rows.media_opt_in {
            self.pulse.start(window, cx);
            let card = self.render_opt_in(entity.read(cx), colors, cx);
            self.sprite.update(cx, |sprite, cx| {
                sprite.set_colors(colors.icon, colors.icon_fill, false, cx);
            });
            return card;
        }
        self.pulse.stop(window);
        let (open, toggled, travel) = {
            let header = self.header.read(cx);
            (
                header.filters_open(),
                header.toggled(),
                header.filter_travel(),
            )
        };
        let body = if let Some(empty) = self.rows.empty {
            let message = text(empty);
            div()
                .id("library-media-empty")
                .role(Role::Status)
                .aria_label(message.clone())
                .py(LIBRARY_LIST.empty_padding)
                .text_center()
                .opacity(LIBRARY.empty_opacity)
                .child(message)
                .into_any_element()
        } else {
            self.render_grid(colors, width, cx)
        };
        let results = div()
            .id("library-media-results")
            .role(Role::List)
            .aria_label(text(LibraryText::LibraryMedia))
            .relative()
            .flex_1()
            .min_h_0()
            .px(LIBRARY_LIST.list_padding)
            .child(body);
        let results = if toggled && cx.theme().animations_enabled(cx) {
            results
                .with_animation(
                    ("library-media-shift", usize::from(open)),
                    Animation::new(cx.theme().duration(LIBRARY_LIST.filter_ms))
                        .with_easing(PANEL_EASE.easing()),
                    move |el, progress| {
                        el.top(travel * if open { progress } else { 1.0 - progress })
                    },
                )
                .into_any_element()
        } else {
            results
                .top(if open { travel } else { px(0.0) })
                .into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .text_size(cx.theme().scale_font(LIBRARY.title_size))
            .child(self.header.clone())
            .child(results)
            .into_any_element()
    }
}
