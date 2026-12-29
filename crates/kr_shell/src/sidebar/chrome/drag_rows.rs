//! The sidebar's rows while one of them is dragged. The dragged row leaves the
//! list, so its neighbours close up and the drop line sits between them.
use std::time::Instant;

use gpui::{App, Context, Pixels, Point as GpuiPoint, ScrollHandle, Window, point, px};
use kr_core::{
    core::geometry::Point,
    presentation::{
        folder_guides::fill_folder_guides, folders::FolderRowKind, multi_page::SplitDrop,
    },
    state::store::Store,
};
use kr_ui::ActiveTheme as _;

use super::{SidebarChrome, split_panes_array};
use crate::sidebar::{
    row_motion::{Relisted, keep_filled, row_origin},
    tab_drag::{DisplayedRow, DragSlotKey, DragSource, DropTarget, list_target},
};

impl SidebarChrome {
    fn row_scroll(&self) -> ScrollHandle {
        self.list_scroll.0.borrow().base_handle.clone()
    }

    /// Lists the rows of the Space, without those the pointer carries. `landed`
    /// says that the browser placed them.
    pub(super) fn show_rows(&mut self, store: &Store, landed: bool) {
        self.displayed_rows.clear();
        let folders = store.folders();
        let pages = store.multi_page();
        let unfiled = |id| DisplayedRow::Tab {
            id,
            folder: None,
            depth: 0,
            split_panes: split_panes_array(pages, id),
        };
        for row in self.sections.folder_rows() {
            match row.kind {
                FolderRowKind::Folder(id) => {
                    if let Some(folder) = folders.find(id) {
                        self.displayed_rows.push(DisplayedRow::Folder {
                            id,
                            depth: row.depth,
                            collapsed: folder.collapsed,
                            parent: folder.parent,
                        });
                    }
                }
                FolderRowKind::Tab(id) => {
                    self.displayed_rows.push(DisplayedRow::Tab {
                        id,
                        folder: store.tabs().find(id).and_then(|tab| tab.folder),
                        depth: row.depth,
                        split_panes: split_panes_array(pages, id),
                    });
                }
            }
        }

        let has_folders = !self.sections.folder_rows().is_empty();
        let has_pinned = !self.sections.pinned().is_empty();
        if has_folders && has_pinned {
            self.displayed_rows.push(DisplayedRow::PinnedHeader);
        }
        self.displayed_rows
            .extend(self.sections.pinned().iter().map(|row| unfiled(row.id)));
        // Only a real pinned section needs its own divider slot.
        if has_folders || has_pinned {
            self.displayed_rows.push(DisplayedRow::TodayHeader);
        }
        if !self.layout.sidebar_icon_only {
            self.displayed_rows.push(DisplayedRow::NewTabRow);
        }
        self.displayed_rows
            .extend(self.sections.today().iter().map(|row| unfiled(row.id)));
        if self.layout.sidebar_icon_only {
            self.displayed_rows.push(DisplayedRow::NewTabRow);
        }

        if !landed
            && let Some(key) = self.drag.lifted()
            && let Some((at, count)) = extent(&self.displayed_rows, key)
        {
            self.displayed_rows.drain(at..at + count);
        }
        fill_folder_guides(
            &mut self.folder_guides,
            self.displayed_rows
                .iter()
                .map(|row| row.depth().unwrap_or_default()),
        );
    }

    /// Takes the dragged rows out of the list, or puts them back, and moves the
    /// others to their new places.
    pub(super) fn relist(&mut self, cx: &App) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let now = Instant::now();
        let scroll = self.row_scroll();
        let theme = cx.theme();
        self.row_motion
            .before_publication(&self.displayed_rows, &scroll, now);
        let source = match self.drag.source {
            Some(DragSource::Tab(id) | DragSource::Essential(id)) => Some(DragSlotKey::Tab(id)),
            Some(DragSource::Folder(id)) => Some(DragSlotKey::Folder(id)),
            None => None,
        };
        let shown = self.displayed_rows.len();
        let left = source.and_then(|key| extent(&self.displayed_rows, key));
        self.show_rows(session.read(cx).store(), false);
        let returned = shown < self.displayed_rows.len();
        let found = if returned {
            source.and_then(|key| extent(&self.displayed_rows, key))
        } else {
            left.filter(|_| self.displayed_rows.len() < shown)
        };
        let (at, count) = found.unwrap_or((self.displayed_rows.len(), 0));
        {
            let mut recorder = self.drag.recorder.borrow_mut();
            if returned {
                recorder.open_up(at, count);
            } else {
                recorder.close_up(at, count);
            }
            recorder.retain_below(self.displayed_rows.len());
        }
        let slid = keep_filled(self.displayed_rows.len(), &scroll);
        if theme.animations_enabled(cx) {
            let change = Relisted {
                at,
                count,
                returned,
                slid,
            };
            self.row_motion
                .regroup(&self.displayed_rows, &scroll, change, theme, now);
        } else {
            self.row_motion.stop();
        }
    }

    /// Opens the row under the drag for a split, or closes it again.
    pub(super) fn follow_split(&mut self, cx: &App) {
        let theme = cx.theme();
        let animate = theme.animations_enabled(cx);
        self.split.follow(
            &self.drag,
            &self.displayed_rows,
            animate,
            theme,
            Instant::now(),
        );
    }

    pub(super) fn update_drag_target(&mut self, window: &Window, cx: &Context<Self>) {
        let Some(source) = self.drag.source else {
            return;
        };
        if let Some(bounds) = *self.favorites_bounds_cell.borrow() {
            self.favorites.set_bounds(bounds);
        }
        let home = self.drag.is_home(&self.displayed_rows, &self.row_scroll());
        if !home && self.drag.leave_home() {
            self.relist(cx);
        }

        let mut target = if home {
            DropTarget::None
        } else {
            self.target_at_pointer(source, true, cx)
        };
        let row = match target {
            DropTarget::Split { row, .. } => Some(row),
            DropTarget::None
            | DropTarget::Essentials { .. }
            | DropTarget::List { .. }
            | DropTarget::Folder { .. }
            | DropTarget::SplitBlocked { .. } => None,
        };
        let rests = self.drag.rests_on(
            row,
            window,
            cx,
            |this| &mut this.drag,
            |this, window, cx| {
                this.update_drag_target(window, cx);
                this.drag.move_ghost(window, cx);
                cx.notify();
            },
        );
        if row.is_some() && !rests {
            target = self.target_at_pointer(source, false, cx);
        }
        self.drag.target = target;

        let theme = cx.theme();
        let animate = theme.animations_enabled(cx);
        let gap = match target {
            DropTarget::Essentials { slot } => Some(slot),
            DropTarget::None
            | DropTarget::List { .. }
            | DropTarget::Folder { .. }
            | DropTarget::Split { .. }
            | DropTarget::SplitBlocked { .. } => None,
        };
        self.favorites.show_gap(gap, theme, animate);
        self.drag.reshape(animate, Instant::now());
        self.follow_split(cx);
    }

    /// What a drop at the pointer would do, with splits among it or not.
    fn target_at_pointer(&self, source: DragSource, splits: bool, cx: &App) -> DropTarget {
        let Some(session) = self.session.upgrade() else {
            return DropTarget::None;
        };
        let pointer = self.drag.pointer;
        let mut recorder = self.drag.recorder.borrow_mut();
        let in_surface = recorder.surface_bounds.is_none_or(|b| {
            pointer.x >= b.origin.x
                && pointer.y >= b.origin.y
                && pointer.x < b.origin.x + b.size.width
                && pointer.y < b.origin.y + b.size.height
        });
        let under_downloads = self.downloads_clip > Pixels::ZERO
            && recorder
                .list_bounds
                .is_some_and(|bounds| pointer.y >= bounds.bottom());
        if !in_surface || under_downloads {
            return DropTarget::None;
        }
        if self.favorites.dragging()
            && let Some(slot) = self.favorites.slot_at_window_point(pointer, cx.theme())
        {
            return DropTarget::Essentials { slot };
        }
        let session = session.read(cx);
        let store = session.store();
        list_target(
            Point {
                x: f32::from(pointer.x),
                y: f32::from(pointer.y),
            },
            false,
            self.layout.sidebar_icon_only,
            store.window().right_to_left,
            source,
            self.drag.pane,
            &self.displayed_rows,
            recorder.measured_slots(&self.displayed_rows, Some(&self.row_scroll())),
            store.folders(),
            |dragged, beside| {
                if splits {
                    session.split_drop_at(dragged, beside)
                } else {
                    SplitDrop::Reorder
                }
            },
        )
    }

    /// Ends the drag with nothing moved: the list opens at the row's own place,
    /// and the ghost goes back there.
    pub(super) fn return_drag_to_source(&mut self, window: &Window, cx: &Context<Self>) {
        self.drag.go_home();
        self.relist(cx);
        if let Some(origin) = self.drag_source_origin(cx) {
            let grab = self.drag.grab();
            self.drag.origin = origin + point(px(grab.x), px(grab.y));
            let animate = cx.theme().animations_enabled(cx);
            self.drag
                .return_ghost(animate, window, cx, |this| &mut this.drag);
        } else {
            self.drag.clear();
        }
        self.follow_split(cx);
    }

    fn drag_source_origin(&self, cx: &App) -> Option<GpuiPoint<Pixels>> {
        let scroll = self.row_scroll();
        let key = match self.drag.source? {
            DragSource::Essential(id) => {
                return self.favorites.tile_bounds(id, cx.theme()).map(|bounds| {
                    let (dx, dy, _) = self.favorites.sample_offset(id, Instant::now());
                    bounds.origin + point(px(dx), px(dy))
                });
            }
            DragSource::Tab(id) => DragSlotKey::Tab(id),
            DragSource::Folder(id) => DragSlotKey::Folder(id),
        };
        let Some(pane) = self.drag.pane else {
            return row_origin(&self.displayed_rows, key, &scroll);
        };
        let mut recorder = self.drag.recorder.borrow_mut();
        let slot = recorder
            .measured_slots(&self.displayed_rows, Some(&scroll))
            .iter()
            .find(|slot| slot.key == key)?;
        let (_, bounds) = slot.panes.iter().flatten().find(|(id, _)| *id == pane)?;
        Some(point(px(bounds.x), px(bounds.y)))
    }
}

/// Where a row starts and how many rows go with it: a folder has its contents.
fn extent(rows: &[DisplayedRow], key: DragSlotKey) -> Option<(usize, usize)> {
    let at = rows.iter().position(|row| row.slot_key() == key)?;
    let DisplayedRow::Folder { depth, .. } = rows.get(at)? else {
        return Some((at, 1));
    };
    let inside = rows
        .iter()
        .skip(at + 1)
        .take_while(|row| row.depth().is_some_and(|inner| inner > *depth))
        .count();
    Some((at, 1 + inside))
}
