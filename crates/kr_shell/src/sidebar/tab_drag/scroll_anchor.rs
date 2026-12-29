//! Keeps the first stationary sidebar row anchored across host publications.

use gpui::{Pixels, Point as GpuiPoint, ScrollHandle, point};
use kr_core::core::ids::SpaceId;

use super::{DisplayedRow, DragSlotKey, DragSource};

pub(crate) struct DropScrollAnchor {
    key: DragSlotKey,
    previous: usize,
    slot_height: Pixels,
    offset: GpuiPoint<Pixels>,
    dragged: DragSlotKey,
    before: Option<(usize, DisplayedRow)>,
    space: Option<SpaceId>,
}

impl DropScrollAnchor {
    pub(crate) fn capture(
        rows: &[DisplayedRow],
        scroll: &ScrollHandle,
        source: DragSource,
        space: Option<SpaceId>,
    ) -> Option<Self> {
        let offset = scroll.offset();
        if offset.y >= Pixels::ZERO {
            return None;
        }
        let dragged = match source {
            DragSource::Tab(id) | DragSource::Essential(id) => DragSlotKey::Tab(id),
            DragSource::Folder(id) => DragSlotKey::Folder(id),
        };
        let previous = scroll.top_item();
        let mut visible = rows.iter().enumerate().skip(previous).take(2);
        let (previous, key) = visible.find_map(|(index, row)| {
            let key = row.slot_key();
            (key != dragged).then_some((index, key))
        })?;
        Some(Self {
            key,
            previous,
            slot_height: scroll.bounds_for_item(previous)?.size.height,
            offset,
            dragged,
            before: Self::find(rows, dragged),
            space,
        })
    }

    fn find(rows: &[DisplayedRow], key: DragSlotKey) -> Option<(usize, DisplayedRow)> {
        rows.iter()
            .copied()
            .enumerate()
            .find(|(_, row)| row.slot_key() == key)
    }

    /// Keeps the current row stable once the dragged item found its place.
    pub(crate) fn apply(
        &self,
        rows: &[DisplayedRow],
        scroll: &ScrollHandle,
        space: Option<SpaceId>,
    ) -> bool {
        if self.space == space
            && self.offset == scroll.offset()
            && self.before == Self::find(rows, self.dragged)
        {
            return false;
        }
        self.hold(rows, scroll, space);
        true
    }

    /// Keeps the current row stable across any publication. A scroll or
    /// workspace switch wins over a late host response.
    pub(crate) fn hold(
        &self,
        rows: &[DisplayedRow],
        scroll: &ScrollHandle,
        space: Option<SpaceId>,
    ) {
        if self.space != space || self.offset != scroll.offset() {
            return;
        }
        if let Some((current, _)) = Self::find(rows, self.key)
            && current != self.previous
        {
            let distance =
                f32::from(u16::try_from(self.previous.abs_diff(current)).unwrap_or(u16::MAX));
            let delta = self.slot_height * distance;
            scroll.set_offset(point(
                self.offset.x,
                if self.previous < current {
                    self.offset.y - delta
                } else {
                    (self.offset.y + delta).min(Pixels::ZERO)
                },
            ));
        }
    }
}
