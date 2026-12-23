//! The inbox preview panel that opens beside a hovered mail tab.

use std::time::Duration;

use gpui::{Pixels, px};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InboxPanelTokens {
    pub width: Pixels,
    /// The mail list scrolls beyond this height.
    pub list_max_height: Pixels,
    /// Space between a pinned row and the panel beside it.
    pub row_offset: Pixels,
    pub show_delay: Duration,
    /// How long the pointer may be off both the tab and the panel.
    pub hide_delay: Duration,

    /// Buttons floating over the last rows.
    pub action_size: Pixels,
    pub action_icon_size: Pixels,
    pub action_inset: Pixels,
    pub action_gap: Pixels,

    pub mail_padding_inline: Pixels,
    pub mail_padding_block: Pixels,
    pub mail_gap: Pixels,
    pub mail_header_gap: Pixels,
    pub mail_sender_size: Pixels,
    pub mail_subject_size: Pixels,
    pub mail_detail_size: Pixels,
    pub mail_snippet_lines: usize,
    pub mail_snippet_line_height: f32,
    pub mail_age_opacity: f32,
    pub mail_snippet_opacity: f32,
    pub mail_divider_alpha: f32,
    pub mail_hover_alpha: f32,

    pub message_padding: Pixels,
    pub message_gap: Pixels,
    pub message_text_size: Pixels,
    pub message_line_height: f32,
    pub message_opacity: f32,
    pub message_icon_size: Pixels,
    pub message_icon_radius: Pixels,
    pub message_icon_margin: Pixels,

    pub button_gap: Pixels,
    pub button_padding: Pixels,
    pub quiet_button_padding_block: Pixels,
    pub button_hover_opacity: f32,
}

pub const INBOX_PANEL: InboxPanelTokens = InboxPanelTokens {
    width: px(232.0),
    list_max_height: px(340.0),
    row_offset: px(8.0),
    show_delay: Duration::from_millis(400),
    hide_delay: Duration::from_millis(200),

    action_size: px(32.0),
    action_icon_size: px(14.0),
    action_inset: px(8.0),
    action_gap: px(6.0),

    mail_padding_inline: px(12.0),
    mail_padding_block: px(8.0),
    mail_gap: px(2.0),
    mail_header_gap: px(8.0),
    mail_sender_size: px(12.0),
    mail_subject_size: px(11.0),
    mail_detail_size: px(10.0),
    mail_snippet_lines: 2,
    mail_snippet_line_height: 1.4,
    mail_age_opacity: 0.6,
    mail_snippet_opacity: 0.7,
    mail_divider_alpha: 0.08,
    mail_hover_alpha: 0.06,

    message_padding: px(12.0),
    message_gap: px(8.0),
    message_text_size: px(12.0),
    message_line_height: 1.45,
    message_opacity: 0.7,
    message_icon_size: px(28.0),
    message_icon_radius: px(6.0),
    message_icon_margin: px(12.0),

    button_gap: px(4.0),
    button_padding: px(8.0),
    quiet_button_padding_block: px(4.0),
    button_hover_opacity: 0.9,
};

/// Unread count under a pinned tab's title.
pub const ROW_DETAIL_SIZE: Pixels = px(10.0);
pub const ROW_DETAIL_OPACITY: f32 = 0.6;
