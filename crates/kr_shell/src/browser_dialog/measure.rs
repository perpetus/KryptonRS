//! The height of a card before it is drawn. The drawn card corrects it.

use gpui::{App, FontWeight, Pixels, px};
use kr_core::model::browser_dialog::{BrowserDialog, DialogControl, DialogField};
use kr_ui::{
    Theme,
    tokens::{
        boost_editor::text_box,
        browser_dialog::{self as tokens, card},
        multi_page::dialog as controls,
    },
};

use crate::chrome::text_measure::{TextMeasure, line_height, stacked};

pub(super) fn card_height(dialog: &BrowserDialog, theme: &Theme, cx: &App) -> Pixels {
    let measure = TextMeasure::new(theme, cx);
    let body = theme.scale_font(theme.typography.size);
    let padding = (card::PADDING + theme.sizes.menu.border_width) * 2.0;
    let width = card::WIDTH - padding;
    let text = |text: &str, weight, width| measure.height(text, body, weight, width);

    let mut sections = Vec::new();
    let close = theme.spacing.button_size;
    let mut title = px(0.0);
    let mut title_width = width;
    if dialog.icon.is_some() {
        title = title.max(tokens::ICON_SIZE);
        title_width -= tokens::ICON_SIZE + controls::HEADER_GAP;
    }
    if dialog.dismissal.close_button {
        title = title.max(close);
        title_width -= close + controls::HEADER_GAP;
    }
    if !dialog.title.is_empty() {
        title = title.max(text(&dialog.title, FontWeight::SEMIBOLD, title_width));
    }
    if title > px(0.0) {
        sections.push(title);
    }
    if !dialog.subtitle.is_empty() {
        sections.push(text(&dialog.subtitle, FontWeight::NORMAL, width));
    }
    let field = |field: &DialogField| match &field.control {
        DialogControl::Paragraph {
            heading, text: own, ..
        } => {
            let own = text(&own.text, FontWeight::NORMAL, width);
            if heading.is_empty() {
                own
            } else {
                own + tokens::HEADING_GAP + text(heading, FontWeight::SEMIBOLD, width)
            }
        }
        DialogControl::Checkbox { label, .. } => {
            let width = width - controls::CHECK_SIZE - controls::CHECK_GAP;
            text(&label.text, FontWeight::NORMAL, width).max(controls::CHECK_SIZE)
        }
        DialogControl::Choice { label, .. } | DialogControl::Text { label, .. } => {
            let header = if label.is_empty() {
                px(0.0)
            } else {
                line_height(body) + text_box::HEADER_GAP
            };
            header + text_box::MIN_HEIGHT
        }
        DialogControl::Command { .. } => controls::BUTTON_HEIGHT,
        DialogControl::Separator => px(1.0),
    };
    sections.extend(dialog.fields.iter().map(field));
    if !dialog.buttons.is_empty() {
        sections.push(controls::BUTTON_HEIGHT);
    }
    padding + stacked(sections.into_iter(), card::GAP)
}
