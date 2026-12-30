//! The quick window's own minimize, maximize and close buttons
//! (`chrome_header.cpp:201-215`). They take plain clicks.

use gpui::prelude::*;
use gpui::{Div, Pixels, Rgba, div, px};
use kr_ui::{
    FocusStop, Theme,
    tokens::{chrome::CAPTION, settings::QUICK_WINDOW},
};

use super::{QuickHost, with_tooltip};
use crate::{
    appearance_sync::{caption_metrics, caption_sizes},
    header::{
        drawn_captions::{lit_together, separate_button},
        window_buttons::{ButtonLook, send, window_buttons},
    },
};

/// Whether the buttons come before the address.
pub(super) fn leading() -> bool {
    caption_metrics().captions_leading
}

/// The room the buttons take in the bar.
pub(super) fn width() -> Pixels {
    caption_sizes().map_or(CAPTION.button_width * 3.0, |_| {
        px(caption_metrics().caption_inset())
    })
}

pub(super) fn render(
    host: &QuickHost,
    maximized: bool,
    active: bool,
    ink: Rgba,
    theme: &Theme,
) -> Div {
    let look = ButtonLook {
        ink,
        hover: theme.palette.button_hover,
        pressed: theme.palette.button_pressed,
        height: QUICK_WINDOW.bar_height,
    };
    let metrics = caption_metrics();
    let ids = ["quick-minimize", "quick-maximize", "quick-close"];
    let mut buttons = window_buttons(ids, maximized).map(|button| {
        let press = send(button.command, &host.browser);
        let drawn = match caption_sizes() {
            None => button.render(look, None, press, theme),
            Some(sizes) => separate_button(&button, sizes, ink, active, press, theme)
                .w(px(metrics.caption_button_width))
                .h(QUICK_WINDOW.bar_height),
        };
        let drawn = with_tooltip(drawn, button.id, button.label, &host.session);
        FocusStop::new(drawn, px(0.0)).inset()
    });
    if metrics.captions_leading {
        // Close, minimize, maximize.
        buttons.rotate_right(1);
    }
    lit_together(div())
        .flex_none()
        .flex()
        .when(caption_sizes().is_some(), |el| {
            el.px(px(metrics.caption_edge))
        })
        .children(buttons)
}
