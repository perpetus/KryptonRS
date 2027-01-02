//! The search bar while it holds a question to the assistant.

use gpui::{Pixels, px};

/// Sizes of the question's field and of the row of controls under it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChatBarTokens {
    /// More lines than this scroll.
    pub maximum_lines: usize,
    /// The row of controls, with the space below it.
    pub tools_height: Pixels,
    pub tools_bottom: Pixels,
    pub tools_gap: Pixels,
    pub button_height: Pixels,
    pub button_padding: Pixels,
    pub button_gap: Pixels,
    pub page_width: Pixels,
    pub page_icon: Pixels,
    pub page_close: Pixels,
    pub page_close_glyph: Pixels,
    pub send_size: Pixels,
    pub send_glyph: Pixels,
    /// How visible the send button is while there's nothing to send.
    pub send_idle_opacity: f32,
    /// The mark before the question, larger than an icon.
    pub mark_size: Pixels,
    /// The button that turns the search into a chat, and the key on it.
    pub hint_minimum_width: Pixels,
    pub key_padding: Pixels,
    pub key_radius: Pixels,
    /// How long the field takes to come in after a switch.
    pub switch_ms: f32,
    pub switch_shift: Pixels,
}

/// Default sizes.
pub const CHAT_BAR: ChatBarTokens = ChatBarTokens {
    maximum_lines: 8,
    tools_height: px(38.0),
    tools_bottom: px(8.0),
    tools_gap: px(6.0),
    button_height: px(28.0),
    button_padding: px(9.0),
    button_gap: px(6.0),
    page_width: px(230.0),
    page_icon: px(14.0),
    page_close: px(18.0),
    page_close_glyph: px(9.0),
    send_size: px(28.0),
    send_glyph: px(15.0),
    send_idle_opacity: 0.35,
    mark_size: px(22.0),
    hint_minimum_width: px(420.0),
    key_padding: px(5.0),
    key_radius: px(4.0),
    switch_ms: 220.0,
    switch_shift: px(6.0),
};
