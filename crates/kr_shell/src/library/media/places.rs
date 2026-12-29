//! Where the grid's files are, for the pictures that the browser sends and for
//! the preview that grows out of a tile.

use std::{
    cell::{Cell, RefCell},
    ops::Range,
};

use gpui::{Bounds, Pixels, ScrollStrategy, UniformListScrollHandle, point, px, size};
use kr_core::{core::ids::LibraryItemId, layout::media_preview::fit_picture};
use kr_ui::tokens::{library::LIBRARY, library_panel::LIBRARY_DETAIL, media_preview::TILES_AHEAD};

/// The most pictures that the browser accepts at once.
const MOST_FILES: usize = 600;

/// The grid's layout, shared by the section, its tiles and the preview.
#[derive(Default)]
pub(super) struct GridPlaces {
    pub(super) scroll: UniformListScrollHandle,
    files: RefCell<Vec<LibraryItemId>>,
    /// A tile's side.
    side: Cell<Pixels>,
    /// Pixels in a DIP.
    scale: Cell<f32>,
    /// The rows that the last frame drew.
    rows: RefCell<Range<usize>>,
    /// The file whose picture the preview has taken out of the grid.
    lifted: Cell<Option<LibraryItemId>>,
}

/// The part of a tile that its picture can fill.
pub(super) fn tile_room(side: Pixels) -> Pixels {
    (side - LIBRARY.tile_padding * 2.0).max(px(0.0))
}

impl GridPlaces {
    pub(super) fn set_files(&self, files: impl Iterator<Item = LibraryItemId>) {
        let mut known = self.files.borrow_mut();
        known.clear();
        known.extend(files);
    }

    pub(super) fn set_size(&self, side: Pixels, scale: f32) {
        self.side.set(side);
        self.scale.set(scale);
    }

    pub(super) const fn side(&self) -> Pixels {
        self.side.get()
    }

    /// Pixels in a DIP of the grid's window.
    pub(super) const fn scale(&self) -> f32 {
        let scale = self.scale.get();
        if scale > 0.0 { scale } else { 1.0 }
    }

    /// The longest side of a tile's picture in pixels.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a tile is a few hundred pixels wide"
    )]
    pub(super) fn pixels(&self) -> i32 {
        (f32::from(tile_room(self.side.get())) * self.scale()).ceil() as i32
    }

    pub(super) fn set_rows(&self, rows: Range<usize>) {
        *self.rows.borrow_mut() = rows;
    }

    /// The files in and close to the visible rows.
    pub(super) fn with_visible<T>(
        &self,
        read: impl FnOnce(&mut dyn Iterator<Item = LibraryItemId>) -> T,
    ) -> T {
        let rows = self.rows.borrow();
        let files = self.files.borrow();
        let columns = LIBRARY_DETAIL.media_columns;
        let ahead = self.rows_ahead();
        let visible = if rows.is_empty() {
            0..0
        } else {
            rows.start.saturating_sub(ahead) * columns..(rows.end + ahead) * columns
        };
        read(
            &mut files
                .iter()
                .copied()
                .skip(visible.start)
                .take(visible.len().min(MOST_FILES)),
        )
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a few rows"
    )]
    fn rows_ahead(&self) -> usize {
        (TILES_AHEAD / self.row_height()).ceil() as usize
    }

    fn row_height(&self) -> Pixels {
        self.side.get() + LIBRARY.grid_gap
    }

    pub(super) const fn lifted(&self) -> Option<LibraryItemId> {
        self.lifted.get()
    }

    /// Returns whether it changed.
    pub(super) fn lift(&self, file: Option<LibraryItemId>) -> bool {
        self.lifted.replace(file) != file
    }

    fn index(&self, file: LibraryItemId) -> Option<usize> {
        self.files.borrow().iter().position(|known| *known == file)
    }

    /// Scrolls the file's tile into view.
    pub(super) fn reveal(&self, file: LibraryItemId) {
        if let Some(index) = self.index(file) {
            self.scroll.scroll_to_item(
                index / LIBRARY_DETAIL.media_columns,
                ScrollStrategy::Nearest,
            );
        }
    }

    /// Where the grid shows a file's picture, in its window. `picture` is the
    /// picture's own size. None when the tile is scrolled away.
    pub(super) fn picture(
        &self,
        file: LibraryItemId,
        picture: (f32, f32),
    ) -> Option<Bounds<Pixels>> {
        let index = self.index(file)?;
        let columns = LIBRARY_DETAIL.media_columns;
        let (row, column) = (index / columns, index % columns);
        let side = self.side.get();
        let state = self.scroll.0.borrow();
        let list = state.base_handle.bounds();
        let tile = Bounds::new(
            point(
                list.origin.x + LIBRARY.grid_padding + (side + LIBRARY.grid_gap) * column,
                list.origin.y
                    + state.base_handle.offset().y
                    + self.row_height() * row
                    + LIBRARY.grid_gap / 2.0,
            ),
            size(side, side),
        );
        if side <= px(0.0) || !tile.intersects(&list) {
            return None;
        }
        let room = f32::from(tile_room(side));
        let (width, height) = fit_picture(picture, (room, room));
        let shown = size(px(width), px(height));
        Some(Bounds::new(
            point(
                tile.center().x - shown.width / 2.0,
                tile.center().y - shown.height / 2.0,
            ),
            shown,
        ))
    }
}
