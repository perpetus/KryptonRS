//! How much room a question takes in the bar.

use std::sync::Arc;

use gpui::{Pixels, Size, TextSystem, px, size};
use kr_ui::{
    Theme, prose_line_count, prose_line_height, search_font, search_font_size,
    tokens::{chat_bar::CHAT_BAR, search::OVERLAY},
};

/// The question to make room for.
pub(crate) struct Draft<'a> {
    pub(crate) text: &'a str,
    pub(crate) text_system: &'a Arc<TextSystem>,
}

/// How large a field shows `draft` when it has room for `width`. At least one
/// line, and more than `maximum_lines` scroll.
pub(crate) fn prose_size(
    draft: &Draft<'_>,
    width: f32,
    maximum_lines: usize,
    font_size: Pixels,
    scale: f32,
    theme: &Theme,
) -> Size<Pixels> {
    // Whole pixels, so that the field wraps where this did.
    let width = px((width.max(1.0) * scale).floor() / scale);
    let lines = prose_line_count(
        draft.text,
        &search_font(theme),
        font_size,
        width,
        maximum_lines,
        draft.text_system,
    )
    .max(1);
    #[expect(
        clippy::cast_precision_loss,
        reason = "the field shows a handful of lines"
    )]
    let lines = lines as f32;
    size(width, prose_line_height(font_size) * lines)
}

/// The parts of the card above its rows while it holds a question.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ChatFrame {
    /// The question's lines, without the space around them.
    pub(crate) text: Size<Pixels>,
    /// The field with that space. One line is as high as the search field.
    pub(crate) field_height: Pixels,
    pub(crate) tools_height: Pixels,
}

impl ChatFrame {
    /// Room for `draft` in a card `card_width` wide, whose search field is
    /// `input_height` high.
    pub(crate) fn measure(
        draft: &Draft<'_>,
        card_width: f32,
        input_height: f32,
        attached: bool,
        scale: f32,
        theme: &Theme,
    ) -> Self {
        let sides = (OVERLAY.border_width + input_margin(attached, theme)) * 2.0;
        let icon = theme.spacing.icon_size + OVERLAY.icon_gap;
        let text = prose_size(
            draft,
            f32::from(px(card_width) - sides - icon),
            CHAT_BAR.maximum_lines,
            search_font_size(theme, attached),
            scale,
            theme,
        );
        let first = prose_line_height(search_font_size(theme, attached));
        Self {
            text,
            field_height: px(input_height) + text.height - first,
            tools_height: CHAT_BAR.tools_height + CHAT_BAR.tools_bottom,
        }
    }

    pub(crate) fn height(self) -> f32 {
        f32::from(self.field_height + self.tools_height)
    }
}

/// The space on either side of the bar's field.
pub(crate) fn input_margin(attached: bool, theme: &Theme) -> Pixels {
    if attached {
        theme.spacing.field_padding
    } else {
        OVERLAY.input_margin + OVERLAY.input_padding
    }
}
