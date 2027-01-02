//! The menu of saved chats in the chat's title.

use gpui::{Pixels, px};

/// Sizes of the menu and its rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChatsMenuTokens {
    pub width: Pixels,
    pub row_height: Pixels,
    pub row_padding: Pixels,
    /// Chats that show before the list scrolls.
    pub visible_rows: usize,
    /// Between the button and the menu.
    pub menu_gap: Pixels,
}

/// Default sizes.
pub const CHATS_MENU: ChatsMenuTokens = ChatsMenuTokens {
    width: px(272.0),
    row_height: px(32.0),
    row_padding: px(8.0),
    visible_rows: 10,
    menu_gap: px(6.0),
};
