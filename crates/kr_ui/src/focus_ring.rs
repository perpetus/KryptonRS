//! The system focus rectangle that keyboard focus shows around a control.

use gpui::prelude::*;
use gpui::{App, FocusHandle, IntoElement, Pixels, RenderOnce, Window, div};

use crate::{ActiveTheme as _, color::wash, tokens::native_controls::focus};

/// Whether `handle` has focus that the keyboard moved there.
#[must_use]
pub fn keyboard_focused(handle: &FocusHandle, window: &Window) -> bool {
    handle.is_focused(window) && window.last_input_was_keyboard()
}

/// Draws the focus rectangle around its positioned parent.
#[derive(IntoElement)]
pub struct FocusRing {
    radius: Pixels,
    inline: Pixels,
    block: Pixels,
}

impl FocusRing {
    /// A ring around a button whose corner radius is `radius`.
    #[must_use]
    pub const fn new(radius: Pixels) -> Self {
        Self {
            radius,
            inline: focus::BUTTON_MARGIN,
            block: focus::BUTTON_MARGIN,
        }
    }

    /// Sets how far the ring reaches outside the control.
    #[must_use]
    pub const fn margin(mut self, inline: Pixels, block: Pixels) -> Self {
        self.inline = inline;
        self.block = block;
        self
    }
}

impl RenderOnce for FocusRing {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        if let Some(style) = theme.look.style().filter(|_| !theme.system.high_contrast) {
            let focus = style.focus;
            // A control in a parent that clips keeps the ring inside.
            let reach = if self.inline == Pixels::ZERO {
                Pixels::ZERO
            } else {
                focus.offset + focus.width
            };
            return div()
                .absolute()
                .inset(-reach)
                .rounded(self.radius + reach)
                .border(focus.width)
                .border_color(wash(theme.accent, focus.opacity));
        }
        let (outer, inner) = if theme.system.high_contrast {
            (theme.palette.text, theme.palette.overlay)
        } else {
            (
                focus::OUTER.get(theme.appearance),
                focus::INNER.get(theme.appearance),
            )
        };
        div()
            .absolute()
            .left(-self.inline)
            .right(-self.inline)
            .top(-self.block)
            .bottom(-self.block)
            .rounded(self.radius + focus::BUTTON_MARGIN)
            .border(focus::OUTER_WIDTH)
            .border_color(outer)
            .child(
                div()
                    .size_full()
                    .rounded(self.radius + focus::INNER_WIDTH)
                    .border(focus::INNER_WIDTH)
                    .border_color(inner),
            )
    }
}
