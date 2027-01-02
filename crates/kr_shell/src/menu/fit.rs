//! Keeps an open menu as tall as its rows.
//!
//! The size of a menu is worked out before it opens, from the text and sizes
//! of its rows. At some display scales, and with other fonts, the rows come
//! out a little taller than that. The card then grows by what is missing, and
//! scrolls once the screen has no more room.

use gpui::{App, Context, ScrollHandle, WeakEntity, Window};

use super::{geometry::MenuGeometry, view::MenuPopupView};

/// Differences up to this come from rounding, and nothing is cut off.
const TOLERANCE_DIP: f32 = 0.5;

/// Called once the rows are laid out: compares them with the card.
pub(super) fn check(
    rows: &ScrollHandle,
    geometry: &MenuGeometry,
    view: &WeakEntity<MenuPopupView>,
    window: &Window,
    cx: &mut App,
) {
    let missing = f32::from(rows.max_offset().y);
    if missing <= TOLERANCE_DIP || geometry.grown_by(missing).is_none() {
        return;
    }
    let (view, shown) = (view.clone(), *geometry);
    window.defer(cx, move |window, cx| {
        drop(view.update(cx, |menu, cx| menu.grow(missing, &shown, window, cx)));
    });
}

impl MenuPopupView {
    fn grow(
        &mut self,
        missing: f32,
        measured: &MenuGeometry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Another menu or page of it can be there by now.
        if self.is_hidden() || self.geometry() != *measured {
            return;
        }
        if let Some(geometry) = measured.grown_by(missing) {
            self.set_geometry(geometry);
            self.place_at_current_size(window, false);
            cx.notify();
        }
    }
}
