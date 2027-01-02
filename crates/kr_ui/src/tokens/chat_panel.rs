//! The chat beside a page, and the one that fills a new tab.

use gpui::{Pixels, px};

/// Sizes of the title, of an empty chat, and of the cards at the question.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChatPanelTokens {
    pub header_padding: Pixels,
    pub header_gap: Pixels,
    pub header_button: Pixels,
    pub header_icon: Pixels,
    /// The mark over an empty chat, and the space below it.
    pub greeting_mark: Pixels,
    pub greeting_gap: Pixels,
    pub greeting_scale: f32,
    /// What an empty chat offers.
    pub offers_width: Pixels,
    pub offer_height: Pixels,
    /// An offer with a second line.
    pub offer_height_tall: Pixels,
    pub offer_padding: Pixels,
    pub offer_gap: Pixels,
    pub offer_icon: Pixels,
    /// The space between the question, its suggestions and its cards.
    pub gap: Pixels,
    pub question_padding: Pixels,
    pub question_top: Pixels,
    /// Suggestions.
    pub chip_height: Pixels,
    pub chip_padding: Pixels,
    pub chip_icon: Pixels,
    /// Cards that wait for the user.
    pub card_padding: Pixels,
    pub card_gap: Pixels,
    pub card_icon: Pixels,
    pub card_buttons_gap: Pixels,
    /// What a request shares scrolls beyond this height.
    pub preview_height: Pixels,
    pub inset_padding: Pixels,
    pub code_scale: f32,
    pub choice_height: Pixels,
    pub choice_gap: Pixels,
    /// Lines of a task before its field scrolls.
    pub task_lines: usize,
    /// How long a new card ignores the pointer, which was on its way to
    /// something else.
    pub card_shield_ms: u64,
}

/// Default sizes.
pub const CHAT_PANEL: ChatPanelTokens = ChatPanelTokens {
    header_padding: px(10.0),
    header_gap: px(4.0),
    header_button: px(28.0),
    header_icon: px(16.0),
    greeting_mark: px(56.0),
    greeting_gap: px(16.0),
    greeting_scale: 1.5,
    offers_width: px(420.0),
    offer_height: px(38.0),
    offer_height_tall: px(52.0),
    offer_padding: px(10.0),
    offer_gap: px(10.0),
    offer_icon: px(16.0),
    gap: px(8.0),
    question_padding: px(12.0),
    question_top: px(11.0),
    chip_height: px(30.0),
    chip_padding: px(10.0),
    chip_icon: px(14.0),
    card_padding: px(14.0),
    card_gap: px(8.0),
    card_icon: px(16.0),
    card_buttons_gap: px(8.0),
    preview_height: px(132.0),
    inset_padding: px(10.0),
    code_scale: 1.6,
    choice_height: px(30.0),
    choice_gap: px(4.0),
    task_lines: 6,
    card_shield_ms: 500,
};
