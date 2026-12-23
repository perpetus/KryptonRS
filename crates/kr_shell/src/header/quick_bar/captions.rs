//! The quick window's own minimize, maximize and close buttons
//! (`chrome_header.cpp:201-215`). They take plain clicks.

use gpui::prelude::*;
use gpui::{Div, Rgba, div, px};
use kr_ui::{FocusStop, Theme, tokens::settings::QUICK_WINDOW};

use super::{QuickHost, with_tooltip};
use crate::header::window_buttons::{ButtonLook, window_buttons};

pub(super) fn render(host: &QuickHost, maximized: bool, ink: Rgba, theme: &Theme) -> Div {
    let look = ButtonLook {
        ink,
        hover: theme.palette.button_hover,
        pressed: theme.palette.button_pressed,
        height: QUICK_WINDOW.bar_height,
    };
    let ids = ["quick-minimize", "quick-maximize", "quick-close"];
    let buttons = window_buttons(ids, maximized).map(|button| {
        let button = with_tooltip(
            button.render(look, None, &host.browser, theme),
            button.id,
            button.label,
            &host.session,
        );
        FocusStop::new(button, px(0.0)).inset()
    });
    div().flex_none().flex().children(buttons)
}
