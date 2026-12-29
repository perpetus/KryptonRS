//! The room the media cards take at the bottom of the sidebar.
//!
//! It is worked out from the Store. A view that reads the deck itself is drawn
//! again with every tick of a card, and the sidebar only cares how many cards
//! there are.

use gpui::prelude::*;
use gpui::{Pixels, StyleRefinement, px};
use kr_core::{
    layout::shell_layout::ShellLayout, model::layout::TabLayout,
    presentation::library::media::media_cards,
};
use kr_ui::tokens::library::MEDIA_CONTROLS;

use crate::ShellSession;

pub(super) fn card_height() -> Pixels {
    let t = MEDIA_CONTROLS;
    t.button_size + 2.0 * (t.card_padding_block + px(1.0))
}

/// The height of a collapsed stack of `cards`.
pub(super) fn height(cards: usize, layout: &ShellLayout) -> Pixels {
    if cards == 0 || layout.tabs != TabLayout::Vertical || layout.sidebar_icon_only {
        return Pixels::ZERO;
    }
    let levels = cards.saturating_sub(1).min(MEDIA_CONTROLS.max_peek);
    card_height() + MEDIA_CONTROLS.peek * f32::from(u8::try_from(levels).unwrap_or_default())
}

/// Whether the sidebar shows cards at all.
pub(super) fn shows(model: &ShellSession, layout: &ShellLayout) -> bool {
    model.presented()
        && (layout.sidebar_visible || layout.sidebar_overlays)
        && layout.tabs == TabLayout::Vertical
        && !layout.sidebar_icon_only
}

/// The height the sidebar keeps free for the cards it has now.
pub(crate) fn reserved_height(model: &ShellSession) -> Pixels {
    let store = model.store();
    let cards = media_cards(store.library(), store.tabs(), false).count();
    height(cards, &model.sidebar_layout())
}

/// The stack as the sidebar holds it: a view of its own size, so its clock and
/// its motion redraw the cards and not the sidebar.
pub(crate) fn sidebar_stack(model: &ShellSession) -> impl IntoElement + use<> {
    let height = if shows(model, &model.sidebar_layout()) {
        reserved_height(model)
    } else {
        Pixels::ZERO
    };
    model
        .media_deck()
        .cached(StyleRefinement::default().w_full().flex_none().h(height))
}
