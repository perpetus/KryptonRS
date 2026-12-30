//! A search engine's icon in the address field and in its menu.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{AnyElement, App, ObjectFit, Pixels, RenderImage, SharedString, div, img, relative};
use kr_core::{
    model::browser_services::SearchEngine, presentation::onboarding::icons::onboarding_search_icon,
};
use kr_ui::{
    ActiveTheme as _, OnboardingArtwork, assets::onboarding_artwork,
    tokens::engine_menu::ENGINE_MENU,
};

use crate::{ShellSession, chrome::artwork::bundled};

#[derive(Clone)]
pub(super) enum EngineIcon {
    /// Artwork that ships with the interface.
    Bundled(&'static OnboardingArtwork),
    /// The icon the browser keeps for the engine's site.
    Site(Arc<RenderImage>),
    Letter(SharedString),
}

impl EngineIcon {
    pub(super) fn of(engine: &SearchEngine, session: &ShellSession) -> Self {
        onboarding_search_icon(&engine.keyword, &engine.name)
            .and_then(|id| onboarding_artwork(id.manifest_id()))
            .map(Self::Bundled)
            .or_else(|| {
                engine
                    .icon
                    .and_then(|id| session.resolve_image(id))
                    .map(Self::Site)
            })
            .unwrap_or_else(|| {
                let first = engine.name.trim_start().chars().next();
                let letter: String = first.into_iter().flat_map(char::to_uppercase).collect();
                Self::Letter(letter.into())
            })
    }

    pub(super) fn render(self, size: Pixels, cx: &App) -> AnyElement {
        let theme = cx.theme();
        match self {
            Self::Bundled(artwork) => bundled(artwork, size, theme.appearance, theme.search.text),
            Self::Site(image) => img(image)
                .size(size)
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            Self::Letter(letter) => div()
                .size(size)
                .flex()
                .items_center()
                .justify_center()
                .rounded(theme.resolve_radius(ENGINE_MENU.letter_radius))
                .bg(theme.palette.pill)
                .text_color(theme.palette.text)
                .text_size(size * ENGINE_MENU.letter_scale)
                .line_height(relative(1.0))
                .child(letter)
                .into_any_element(),
        }
    }
}
