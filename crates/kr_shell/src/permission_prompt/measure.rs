//! The permission card's size, from the text and controls it shows.

use gpui::{App, FontWeight, Pixels, TextRun, WindowTextSystem, font, phi, px};
use kr_core::{layout::popup_layout::PopupExtent, model::browser_tools::PermissionPrompt};
use kr_ui::{
    ActiveTheme as _, Theme,
    tokens::{menus::APP_MENU, settings::BROWSER_TOOLS},
};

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
    let text = CardText {
        system: WindowTextSystem::new(cx.text_system().clone()),
        theme,
    };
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

struct CardText<'a> {
    system: WindowTextSystem,
    theme: &'a Theme,
}

impl CardText<'_> {
    /// The height of `text` wrapped to `width`.
    fn height(&self, text: &str, size: Pixels, weight: FontWeight, width: Pixels) -> Pixels {
        let mut font = font(self.theme.typography.family.clone());
        font.weight = weight;
        let run = TextRun {
            len: text.len(),
            font,
            color: gpui::transparent_black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let lines = self
            .system
            .shape_text(text.to_owned().into(), size, &[run], Some(width), None)
            .map_or(1, |lines| {
                lines
                    .iter()
                    .map(|line| line.wrap_boundaries.len() + 1)
                    .sum::<usize>()
            });
        line_height(size) * lines.max(1) as f32
    }
}

/// The height GPUI gives one line of text of this size by default.
fn line_height(size: Pixels) -> Pixels {
    phi().to_pixels(size.into(), size).round()
}

/// `items` above each other with `gap` in between.
fn stacked(items: impl Iterator<Item = Pixels>, gap: Pixels) -> Pixels {
    let (height, count) = items.fold((px(0.0), 0_u16), |(height, count), item| {
        (height + item, count + 1)
    });
    height + gap * f32::from(count.saturating_sub(1))
}
