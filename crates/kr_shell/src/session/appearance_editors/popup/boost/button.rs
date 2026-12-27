//! The native `Action` button (`BoostEditor::Action`): label left and icon
//! right, or a centred icon alone, with a tab stop and a tooltip.

use gpui::prelude::*;
use gpui::{App, Div, ElementId, Rgba, SharedString, Stateful, Window, div, px};
use kr_core::metrics::boost as metrics;
use kr_ui::{
    ActiveTheme as _, FocusRing, IconRole, IconView, Theme, keyboard_focused,
    tokens::{
        boost_editor::{self as tokens, BoostPalette},
        native_controls::button as native,
    },
};

use super::{
    super::focus::{keep_space, tooltip},
    BoostEditor,
};

/// One button's identity and content.
pub(super) struct Action {
    id: ElementId,
    label: Option<SharedString>,
    icon: Option<IconRole>,
    aria: SharedString,
}

impl Action {
    pub(super) fn labelled(
        id: impl Into<ElementId>,
        label: SharedString,
        icon: Option<IconRole>,
    ) -> Self {
        Self {
            id: id.into(),
            aria: label.clone(),
            label: Some(label),
            icon,
        }
    }

    pub(super) fn icon(id: impl Into<ElementId>, icon: IconRole, aria: SharedString) -> Self {
        Self {
            id: id.into(),
            label: None,
            icon: Some(icon),
            aria,
        }
    }
}

/// A button's fills and ink.
#[derive(Clone, Copy)]
pub(super) struct ButtonLook {
    pub(super) fill: Rgba,
    pub(super) hover: Rgba,
    pub(super) pressed: Rgba,
    pub(super) text: Rgba,
}

impl ButtonLook {
    /// The panel's own buttons, filled with its tile colour.
    pub(super) fn tile(colors: &BoostPalette, theme: &Theme) -> Self {
        Self {
            fill: colors.tile,
            hover: theme.palette.button_hover,
            pressed: theme.palette.button_pressed,
            text: colors.text,
        }
    }

    /// Buttons in a flyout, which keep the default control fills.
    pub(super) fn flyout(colors: &BoostPalette, theme: &Theme) -> Self {
        if theme.system.high_contrast {
            return Self::tile(colors, theme);
        }
        Self {
            fill: native::FILL.get(theme.appearance),
            hover: native::HOVER.get(theme.appearance),
            pressed: native::PRESSED.get(theme.appearance),
            text: colors.text,
        }
    }
}

impl BoostEditor {
    pub(super) fn action(
        &self,
        action: Action,
        look: ButtonLook,
        window: &Window,
        cx: &App,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let radius = theme.corner(|corners| corners.button, tokens::RADIUS);
        let focus = self.stops.handle(action.id.clone(), cx);
        // Natively the tooltip repeats the label, so an icon alone has none.
        let tip = action
            .label
            .clone()
            .map(|label| tooltip(&self.session, action.id.clone(), label));
        div()
            .id(action.id)
            .role(gpui::Role::Button)
            .aria_label(action.aria)
            .track_focus(&focus)
            .on_key_down(keep_space)
            .occlude()
            .relative()
            .flex()
            .flex_row()
            .flex_none()
            .items_center()
            .h(px(metrics::BUTTON_HEIGHT))
            .px(px(metrics::PADDING))
            .rounded(radius)
            .bg(look.fill)
            .hover(move |button| button.bg(look.hover))
            .active(move |button| button.bg(look.pressed))
            .when_some(tip, StatefulInteractiveElement::on_hover)
            .when(action.label.is_none(), Styled::justify_center)
            .when_some(action.label, |button, label| {
                button.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(tokens::FONT_SIZE)
                        .text_color(look.text)
                        .child(label),
                )
            })
            .when_some(action.icon, |button, icon| {
                button.child(IconView::new(icon).size(tokens::ICON_SIZE).color(look.text))
            })
            .when(keyboard_focused(&focus, window), |button| {
                button.child(FocusRing::new(radius))
            })
    }
}
