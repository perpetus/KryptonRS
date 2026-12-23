//! Cached themes shared by a window and its owned surfaces.

use std::collections::HashMap;

use gpui::{App, EntityId, Global};

use crate::Theme;

#[derive(Default)]
struct WindowThemes(HashMap<EntityId, Theme>);

impl Global for WindowThemes {}

/// Replaces the resolved palette for one owner and redraws its surfaces.
pub fn set_window_theme(owner: EntityId, theme: Theme, cx: &mut App) {
    cx.default_global::<WindowThemes>().0.insert(owner, theme);
    cx.refresh_window_context(owner);
}

/// Releases the palette when the owning session is dropped.
pub fn remove_window_theme(owner: EntityId, cx: &mut App) {
    if cx.has_global::<WindowThemes>() {
        cx.global_mut::<WindowThemes>().0.remove(&owner);
    }
}

/// Borrows the cached palette for an explicit owner outside a window callback.
#[must_use]
pub fn theme_for_window(owner: Option<EntityId>, cx: &App) -> &Theme {
    owner
        .and_then(|owner| cx.try_global::<WindowThemes>()?.0.get(&owner))
        .unwrap_or_else(|| cx.global::<Theme>())
}
