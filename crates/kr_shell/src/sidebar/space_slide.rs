//! The tab list's way to another Space after a click on its icon.
//!
//! The list the Space had moves out by its own width while the new one follows
//! from the side where the clicked icon is. What moves out are painted copies;
//! the list itself is the new Space's from the first frame. A click during the
//! slide goes on from where everything is.

use std::time::{Duration, Instant};

use gpui::{AnyElement, Bounds, Pixels, Point, div, prelude::*};
use kr_ui::{Theme, tokens::motion::curves};

use super::{
    row_exit::FolderArtwork,
    row_faces::{StillDivider, pinned_heading, still_new_tab},
    tab_row::TabRow,
};

/// What a row of the list showed last.
pub(super) enum StillRow {
    Tab(Box<TabRow>),
    Folder(FolderArtwork),
    PinnedHeading,
    Divider(StillDivider),
    NewTab,
}

/// One row of a list on its way out.
pub(super) struct LeavingRow {
    pub(super) still: StillRow,
    /// Where it was, from the list's origin.
    pub(super) origin: Point<Pixels>,
    pub(super) opacity: f32,
}

struct Page {
    /// From the list that comes in.
    offset: Pixels,
    rows: Vec<LeavingRow>,
}

struct Running {
    /// How far the list that comes in was from its place.
    from: Pixels,
    started: Instant,
    duration: Duration,
    leaving: Vec<Page>,
    row_height: Pixels,
    icon_only: bool,
}

impl Running {
    fn offset(&self, now: Instant) -> Option<Pixels> {
        let elapsed = now.saturating_duration_since(self.started);
        (elapsed < self.duration).then(|| {
            let way = elapsed.as_secs_f32() / self.duration.as_secs_f32();
            self.from * (1.0 - curves::SPACE_SLIDE.evaluate(way))
        })
    }
}

/// The list as it was laid out.
#[derive(Clone, Copy)]
pub(super) struct ListLayout {
    pub(super) width: Pixels,
    /// Of one row, with its gap.
    pub(super) row_height: Pixels,
    pub(super) icon_only: bool,
}

/// Follows a click on a Space's icon with the tab lists.
#[derive(Default)]
pub(super) struct SpaceSlide {
    running: Option<Running>,
}

impl SpaceSlide {
    /// Sends the rows out, to the left if the new Space is `from_right`.
    pub(super) fn start(
        &mut self,
        rows: Vec<LeavingRow>,
        layout: ListLayout,
        from_right: bool,
        duration: Duration,
        now: Instant,
    ) {
        let ListLayout {
            width,
            row_height,
            icon_only,
        } = layout;
        if duration.is_zero() || width <= Pixels::ZERO || row_height <= Pixels::ZERO {
            self.running = None;
            return;
        }
        let side = if from_right { width } else { -width };
        let (position, mut leaving) = self
            .running
            .take()
            .and_then(|running| Some((running.offset(now)?, running.leaving)))
            .unwrap_or_default();
        // A list still on its way out stays unless the new one needs its place.
        leaving.retain_mut(|page| {
            let ahead = (page.offset < Pixels::ZERO) == from_right;
            let visible = (position + page.offset).abs() < width;
            page.offset -= side;
            ahead && visible
        });
        leaving.push(Page {
            offset: -side,
            rows,
        });
        self.running = Some(Running {
            from: position + side,
            started: now,
            duration,
            leaving,
            row_height,
            icon_only,
        });
    }

    pub(super) fn stop(&mut self) {
        self.running = None;
    }

    /// How far the list is from its place, `None` once it is there.
    pub(super) fn step(&mut self, now: Instant) -> Option<Pixels> {
        let offset = self
            .running
            .as_ref()
            .and_then(|running| running.offset(now));
        if offset.is_none() {
            self.running = None;
        }
        offset
    }

    /// The rows on their way out, placed next to the list.
    pub(super) fn leaving(
        &self,
        list: Bounds<Pixels>,
        theme: &Theme,
    ) -> impl Iterator<Item = AnyElement> {
        self.running.iter().flat_map(move |running| {
            running.leaving.iter().flat_map(move |page| {
                page.rows.iter().map(move |row| {
                    div()
                        .absolute()
                        .left(page.offset + row.origin.x)
                        .top(row.origin.y)
                        .w(list.size.width)
                        .h(running.row_height)
                        .opacity(row.opacity)
                        .child(
                            row.still
                                .render(running.row_height, running.icon_only, theme),
                        )
                        .into_any_element()
                })
            })
        })
    }
}

impl StillRow {
    fn render(&self, slot: Pixels, icon_only: bool, theme: &Theme) -> AnyElement {
        let height = slot - theme.spacing.tab_gap;
        let content = match self {
            Self::Tab(row) => return row.frozen_copy().into_any_element(),
            Self::Folder(artwork) => return artwork.render(slot, theme),
            Self::PinnedHeading => {
                return div()
                    .size_full()
                    .flex()
                    .items_center()
                    .px(theme.spacing.tab_padding)
                    .child(pinned_heading(icon_only, theme))
                    .into_any_element();
            }
            Self::Divider(divider) => divider.render(theme),
            Self::NewTab => still_new_tab(height, icon_only, theme),
        };
        div()
            .size_full()
            .pb(theme.spacing.tab_gap)
            .child(content)
            .into_any_element()
    }
}
