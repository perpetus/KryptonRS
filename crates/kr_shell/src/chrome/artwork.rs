//! Icons of browsers and search engines that ship with the interface.

use gpui::prelude::*;
use gpui::{AnyElement, ObjectFit, Pixels, Rgba, SharedString, img, svg};
use kr_ui::{Appearance, OnboardingArtwork};

/// Draws `artwork`, in `tint` when it is a plain outline.
pub(crate) fn bundled(
    artwork: &'static OnboardingArtwork,
    size: Pixels,
    appearance: Appearance,
    tint: Rgba,
) -> AnyElement {
    let file = match appearance {
        Appearance::Dark => artwork.dark_file.unwrap_or(artwork.file),
        Appearance::Light => artwork.file,
    };
    let path = SharedString::from(format!("icons/{file}"));
    if artwork.tint {
        svg()
            .path(path)
            .size(size)
            .text_color(tint)
            .into_any_element()
    } else {
        img(path)
            .size(size)
            .object_fit(ObjectFit::Contain)
            .into_any_element()
    }
}
