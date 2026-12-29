//! Cached themes shared by a window and its owned surfaces.

use gpui::{App, EntityId, Global};

use crate::Theme;

/// One row per browser window: too few for hashing to pay, and every element
/// that reads its theme looks here.
#[derive(Default)]
struct WindowThemes(Vec<(EntityId, Theme)>);

impl Global for WindowThemes {}

/// Replaces the resolved palette for one owner and redraws its surfaces.
pub fn set_window_theme(owner: EntityId, theme: Theme, cx: &mut App) {
    let themes = &mut cx.default_global::<WindowThemes>().0;
    match themes.iter_mut().find(|(id, _)| *id == owner) {
        Some((_, current)) => *current = theme,
        None => themes.push((owner, theme)),
    }
    cx.refresh_window_context(owner);
}

/// Releases the palette when the owning session is dropped.
pub fn remove_window_theme(owner: EntityId, cx: &mut App) {
    if cx.has_global::<WindowThemes>() {
        cx.global_mut::<WindowThemes>()
            .0
            .retain(|(id, _)| *id != owner);
    }
}

/// Borrows the cached palette for an explicit owner outside a window callback.
#[must_use]
pub fn theme_for_window(owner: Option<EntityId>, cx: &App) -> &Theme {
    owner
        .and_then(|owner| {
            let themes = &cx.try_global::<WindowThemes>()?.0;
            themes
                .iter()
                .find_map(|(id, theme)| (*id == owner).then_some(theme))
        })
        .unwrap_or_else(|| cx.global::<Theme>())
}
