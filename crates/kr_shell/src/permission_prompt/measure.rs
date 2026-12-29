//! The permission card's size, from the text and controls it shows.

use gpui::{App, FontWeight, px};
use kr_core::{layout::popup_layout::PopupExtent, model::browser_tools::PermissionPrompt};
use kr_ui::{
    ActiveTheme as _,
    tokens::{menus::APP_MENU, settings::BROWSER_TOOLS},
};

use crate::chrome::text_measure::{TextMeasure, line_height, stacked};

/// Whether the card names a page that differs from the asking site.
pub(super) fn shows_embedding(prompt: &PermissionPrompt) -> bool {
    !prompt.embedding_origin.is_empty() && prompt.embedding_origin != prompt.origin
}

/// The card around everything `prompt` shows, inside `available`.
pub(super) fn card_extent(
    prompt: &PermissionPrompt,
    available: PopupExtent,
    cx: &App,
) -> PopupExtent {
    let theme = cx.theme();
    let text = TextMeasure::new(theme, cx);
    let gap = BROWSER_TOOLS.gap;
    let padding = (BROWSER_TOOLS.prompt_padding + theme.sizes.menu.border_width) * 2.0;
    let width = BROWSER_TOOLS.prompt_width.min(px(available.width));
    let content = width - padding;
    let body = theme.scale_font(theme.typography.size);
    let small = theme.scale_font(theme.typography.size_small);

    let close = theme.spacing.button_size;
    let title = text.height(
        &prompt.origin,
        body,
        FontWeight::SEMIBOLD,
        content - gap - close,
    ) + line_height(small);
    let mut sections = vec![title.max(close)];
    if shows_embedding(prompt) {
        sections.push(
            line_height(small)
                + text.height(&prompt.embedding_origin, small, FontWeight::NORMAL, content),
        );
    }
    let label_width = content - gap - BROWSER_TOOLS.permission_icon_width;
    sections.push(stacked(
        prompt.requests.iter().map(|request| {
            text.height(&request.label, body, FontWeight::NORMAL, label_width)
                .max(BROWSER_TOOLS.prompt_icon_size)
        }),
        gap,
    ));
    if !prompt.message.is_empty() {
        sections.push(text.height(&prompt.message, small, FontWeight::NORMAL, content));
    }
    let button =
        line_height(body) + (APP_MENU.control_padding_block + theme.sizes.menu.border_width) * 2.0;
    let buttons = 1 + usize::from(prompt.allow_once) + usize::from(prompt.allow_always);
    sections.push(stacked(std::iter::repeat_n(button, buttons), gap));

    let height = padding + stacked(sections.into_iter(), gap);
    PopupExtent {
        width: f32::from(width),
        height: f32::from(height).ceil().min(available.height),
    }
}
