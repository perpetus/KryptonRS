//! The address field's dictation button (`command_bar.cpp:309-332`).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, ClickEvent, ElementId, Rgba, Role, SharedString, Window, div};
use kr_core::presentation::actions::ActionItem;
use kr_ui::{
    ActiveTheme as _, FocusStop, HoverFill, Icon, IconRole, IconSurface, IconView, ProgressRing,
    tokens::search::DICTATION_RING_STROKE,
};

use crate::{
    ShellHost,
    chrome::tooltip::{tooltip_hover, tooltip_leave},
};

const ID: &str = "command-bar-microphone";

/// The browser's dictation action as the button shows it.
pub(super) struct Microphone {
    label: SharedString,
    tooltip: SharedString,
    enabled: bool,
    active: bool,
    /// How much of the voice pack has arrived.
    progress: Option<f32>,
}

impl Microphone {
    pub(super) fn new(action: &ActionItem<'_>) -> Self {
        Self {
            label: SharedString::from(action.label.to_owned()),
            tooltip: SharedString::from(action.tooltip.to_owned()),
            enabled: action.enabled,
            active: action.active,
            progress: action.progress,
        }
    }

    pub(super) fn render(
        self,
        host: Rc<dyn ShellHost>,
        on_press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let hover = theme.palette.button_hover;
        let pressed = theme.palette.button_pressed;
        let radius = theme.resolve_radius(theme.radii.button);
        let button = div()
            .id(ID)
            .role(Role::Button)
            .aria_label(self.label)
            .w(theme.spacing.button_size)
            .h(theme.spacing.button_size)
            .rounded(radius)
            .child(
                HoverFill::button(hover, radius)
                    .base(if self.active {
                        pressed
                    } else {
                        Rgba::default()
                    })
                    .pressed(pressed)
                    .enabled(self.enabled),
            )
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .when_some(self.progress, |button, progress| {
                button.child(div().absolute().inset_0().child(ProgressRing {
                    size: theme.spacing.button_size,
                    stroke: DICTATION_RING_STROKE,
                    track: hover,
                    fill: theme.accent,
                    progress,
                    turn: 0.0,
                }))
            })
            .when(self.enabled, |button| button.on_click(on_press))
            .when(!self.tooltip.is_empty(), |button| {
                let tooltip = self.tooltip;
                button.on_hover(move |&hovered, window, cx| {
                    let owner = ElementId::from(ID);
                    if hovered {
                        tooltip_hover(owner, tooltip.clone(), Rc::clone(&host), window, cx);
                    } else {
                        tooltip_leave(&owner, cx);
                    }
                })
            })
            .child(
                IconView::new(Icon::Role(IconRole::Microphone))
                    .size(theme.spacing.icon_size)
                    .color(theme.search.text)
                    .enabled(self.enabled)
                    .surface(IconSurface::Menu),
            );
        // A press leaves focus in the field, or its loss would end the request.
        FocusStop::new(button, radius)
    }
}
