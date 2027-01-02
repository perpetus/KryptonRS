//! The mark that stands for a provider of the assistant: its logo, or a square
//! with letters where Krypton has none.

use gpui::prelude::*;
use gpui::{AnyElement, App, FontWeight, Pixels, Rgba, SharedString, div, relative, rgb};
use kr_core::model::agent::{AgentProvider, ProviderMark};
use kr_ui::{
    ActiveTheme as _, Appearance, Icon, IconSurface, IconView,
    tokens::{
        model_picker::PROVIDER_TILE,
        provider_logos::{LogoShape, ProviderLogo, provider_logo},
    },
};

#[derive(Clone, Debug)]
pub(crate) enum ProviderTile {
    Logo(&'static ProviderLogo),
    Letters { text: SharedString, color: Rgba },
}

/// Two letters that tell names with the same first one apart.
fn letters(name: &str) -> String {
    let mut words = name
        .split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty());
    let mut word = words.next().unwrap_or_default().chars();
    let first = word.next();
    let second = words
        .next()
        .and_then(|next| next.chars().next())
        .or_else(|| word.clone().find(|letter| letter.is_uppercase()))
        .or_else(|| word.next());
    first
        .into_iter()
        .flat_map(char::to_uppercase)
        .chain(second)
        .collect()
}

impl ProviderTile {
    pub(crate) fn of(provider: &AgentProvider) -> Self {
        Self::of_mark(&provider.mark())
    }

    pub(crate) fn of_mark(provider: &ProviderMark) -> Self {
        if let Some(logo) = provider_logo(&provider.icon) {
            return Self::Logo(logo);
        }
        let mut colors = PROVIDER_TILE.colors.into_iter().cycle();
        let color = colors.nth(provider.order as usize % PROVIDER_TILE.colors.len());
        Self::Letters {
            text: letters(&provider.name).into(),
            color: rgb(color.unwrap_or_default()),
        }
    }

    pub(crate) fn render(&self, size: Pixels, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let tile = div()
            .flex_none()
            .size(size)
            .flex()
            .items_center()
            .justify_center();
        let (text, color) = match self {
            Self::Logo(logo) => {
                let layer = |shape: LogoShape| {
                    let color = match theme.appearance {
                        _ if theme.system.high_contrast => theme.palette.text,
                        Appearance::Dark => rgb(shape.dark),
                        Appearance::Light => rgb(shape.light),
                    };
                    IconView::new(Icon::Standalone(shape.file))
                        .size(size * PROVIDER_TILE.logo)
                        .color(color)
                        .surface(IconSurface::Menu)
                };
                let inside = logo.inside.filter(|_| !theme.system.high_contrast);
                return tile
                    .relative()
                    .child(layer(logo.shape))
                    .children(inside.map(|shape| {
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(layer(shape))
                    }))
                    .into_any_element();
            }
            Self::Letters { text, color } => (text, *color),
        };
        let (fill, ink) = if theme.system.high_contrast {
            (theme.palette.pill, theme.palette.text)
        } else {
            (color, gpui::white().into())
        };
        tile.rounded(theme.resolve_radius(size * PROVIDER_TILE.corner))
            .bg(fill)
            .text_color(ink)
            .text_size(size * PROVIDER_TILE.letters)
            .font_weight(FontWeight::SEMIBOLD)
            .line_height(relative(1.0))
            .child(text.clone())
            .into_any_element()
    }
}
