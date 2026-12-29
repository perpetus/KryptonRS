//! The mouse wheel's glide in every window.

use std::time::Duration;

use gpui::App;

use crate::{ActiveTheme as _, tokens::motion::WHEEL_GLIDE_MS};

/// Lets wheel notches glide wherever the window's theme allows motion.
pub(crate) fn register(cx: &mut App) {
    cx.set_wheel_glide(|_, cx| {
        let theme = cx.theme();
        if theme.animations_enabled(cx) {
            theme.duration(WHEEL_GLIDE_MS)
        } else {
            Duration::ZERO
        }
    });
}
