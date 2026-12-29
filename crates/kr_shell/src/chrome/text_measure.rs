//! The height of text before it is drawn, for popups sized to their content.

use gpui::{App, FontWeight, Pixels, TextRun, WindowTextSystem, font, phi, px};
use kr_ui::Theme;

/// Measures text in the interface font.
pub(crate) struct TextMeasure<'a> {
    system: WindowTextSystem,
    theme: &'a Theme,
}

impl<'a> TextMeasure<'a> {
    pub(crate) fn new(theme: &'a Theme, cx: &App) -> Self {
        Self {
            system: WindowTextSystem::new(cx.text_system().clone()),
            theme,
        }
    }

    fn run(&self, text: &str, weight: FontWeight) -> TextRun {
        let mut font = font(self.theme.typography.family.clone());
        font.weight = weight;
        TextRun {
            len: text.len(),
            font,
            color: gpui::transparent_black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        }
    }

    /// The width of `text` on one line.
    pub(crate) fn width(&self, text: &str, size: Pixels) -> Pixels {
        let run = self.run(text, FontWeight::NORMAL);
        self.system
            .shape_text(text.to_owned().into(), size, &[run], None, None)
            .map_or(px(0.0), |lines| {
                lines
                    .iter()
                    .map(|line| line.width())
                    .fold(px(0.0), Pixels::max)
            })
    }

    /// The height of `text` wrapped to `width`.
    pub(crate) fn height(
        &self,
        text: &str,
        size: Pixels,
        weight: FontWeight,
        width: Pixels,
    ) -> Pixels {
        let run = self.run(text, weight);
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
pub(crate) fn line_height(size: Pixels) -> Pixels {
    phi().to_pixels(size.into(), size).round()
}

/// `items` above each other with `gap` in between.
pub(crate) fn stacked(items: impl Iterator<Item = Pixels>, gap: Pixels) -> Pixels {
    let (height, count) = items.fold((px(0.0), 0_u16), |(height, count), item| {
        (height + item, count + 1)
    });
    height + gap * f32::from(count.saturating_sub(1))
}
