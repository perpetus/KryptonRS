//! What the sidebar's tab list and the horizontal strip share for the
//! keyboard: which rows the arrow keys visit, and the menu key.

use gpui::{Bounds, Context, Keystroke, Pixels, point, px, size};
use kr_core::{
    core::{geometry::Rect, ids::TabId},
    model::menu::MenuKind,
};

use super::tab_drag::{DisplayedRow, DragSlotKey};
use crate::ShellSession;

/// The rows the arrow keys visit, in order. The panes of a split tab are Tab
/// stops of their own.
pub(crate) fn key_rows<'a>(
    rows: &'a [DisplayedRow],
    session: &'a ShellSession,
) -> impl Iterator<Item = DragSlotKey> + Clone + 'a {
    let pages = session.store().multi_page();
    rows.iter()
        .filter(move |row| match row {
            DisplayedRow::Tab { id, .. } => pages.split_for_tab(*id).is_none(),
            DisplayedRow::Folder { .. } => true,
            DisplayedRow::PinnedHeader | DisplayedRow::TodayHeader | DisplayedRow::NewTabRow => {
                false
            }
        })
        .map(|row| row.slot_key())
}

/// The tab whose row Tab reaches first.
pub(crate) fn presented_tab(session: &ShellSession) -> Option<TabId> {
    let store = session.store();
    store.multi_page().presented_tab(store.tabs().active())
}

/// Whether a key asks for the focused item's menu.
pub(crate) fn asks_for_menu(keystroke: &Keystroke) -> bool {
    let modifiers = keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform {
        return false;
    }
    match keystroke.key.as_str() {
        "menu" => true,
        "f10" => modifiers.shift,
        _ => false,
    }
}

/// Opens the menu of the row at `bounds`, which are in its own surface.
pub(crate) fn open_row_menu(
    session: &mut ShellSession,
    key: DragSlotKey,
    sidebar: bool,
    bounds: Bounds<Pixels>,
    cx: &mut Context<ShellSession>,
) {
    let anchor = session.surface_bounds_to_frame(sidebar, bounds);
    match key {
        DragSlotKey::Tab(id) => {
            let _ = session.request_menu(MenuKind::Tab, id.get(), anchor, false, cx);
        }
        DragSlotKey::Folder(id) => session.request_folder_menu(id, anchor, anchor, cx),
        DragSlotKey::PinnedHeader | DragSlotKey::TodayHeader | DragSlotKey::NewTabRow => {}
    }
}

/// A measured slot as window bounds.
pub(crate) fn slot_bounds(rect: Rect) -> Bounds<Pixels> {
    Bounds::new(
        point(px(rect.x), px(rect.y)),
        size(px(rect.width), px(rect.height)),
    )
}
