//! Extension drag slot rules shared by pinned chrome and unpinned menu views.

use crate::core::{
    geometry::{Point, Rect},
    ids::ActionId,
};

/// The visible control for one extension in a browser-published list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExtensionTile {
    pub id: ActionId,
    pub bounds: Rect,
}

/// A drop preview, with both indices in the extension subsequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtensionDrop {
    from: usize,
    to: usize,
}

impl ExtensionDrop {
    /// Resolves the pointer against the original unshifted control rectangles.
    /// The retained preview moves visuals while these drop slots stay fixed.
    #[must_use]
    pub fn at(tiles: &[ExtensionTile], from: usize, position: Point) -> Option<Self> {
        let to = extension_slot(tiles, position)?;
        (from != to && from < tiles.len()).then_some(Self { from, to })
    }

    /// Browser order after the drop, as a final zero-based extension index.
    #[must_use]
    pub const fn to(self) -> usize {
        self.to
    }

    /// Which extension the browser should move.
    #[must_use]
    pub fn action(self, tiles: &[ExtensionTile]) -> Option<ActionId> {
        tiles.get(self.from).map(|tile| tile.id)
    }

    /// Shifts only those siblings between the dragged item and its destination.
    #[must_use]
    pub const fn preview_index(self, index: usize) -> usize {
        if index == self.from {
            self.to
        } else if self.from < index && index <= self.to {
            index - 1
        } else if self.to <= index && index < self.from {
            index + 1
        } else {
            index
        }
    }

    /// Computes the visual offset without changing the measured drop slots.
    #[must_use]
    pub fn offset_for(self, tiles: &[ExtensionTile], index: usize) -> Option<Point> {
        let old = tiles.get(index)?.bounds;
        let new = tiles.get(self.preview_index(index))?.bounds;
        Some(Point {
            x: new.x - old.x,
            y: new.y - old.y,
        })
    }

    /// Accepts only the predicted order before rebasing the retained visuals.
    #[must_use]
    pub fn matches_publication(self, tiles: &[ExtensionTile], published: &[ActionId]) -> bool {
        tiles.len() == published.len()
            && tiles
                .iter()
                .enumerate()
                .all(|(index, tile)| published.get(self.preview_index(index)) == Some(&tile.id))
    }
}

/// Uses mouse-down layout for both the start tile and the drop destination.
#[must_use]
pub fn extension_slot(tiles: &[ExtensionTile], position: Point) -> Option<usize> {
    tiles.iter().position(|tile| tile.bounds.contains(position))
}

/// The native extension gesture checks either physical axis against the
/// system metric before transferring capture to the strip or menu.
#[must_use]
pub fn extension_drag_threshold(
    initial: Point,
    current: Point,
    scale: f32,
    threshold: Point,
) -> bool {
    (current.x - initial.x).abs() * scale >= threshold.x
        || (current.y - initial.y).abs() * scale >= threshold.y
}
