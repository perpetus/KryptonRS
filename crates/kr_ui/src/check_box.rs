//! A tick box with its label, for choices that a dialog's button confirms.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, IntoElement, KeyDownEvent, RenderOnce,
    Role, SharedString, Toggled, Window, div,
};

use crate::{
    ActiveTheme as _, Appearance, FocusStop, IconRole, IconView, tokens::multi_page::dialog,
};

type ToggleHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

const DISABLED_OPACITY: f32 = 0.45;

/// Space toggles the box. Enter is left to the dialog's default button.
#[derive(IntoElement)]
pub struct CheckBox {
    id: ElementId,
    name: SharedString,
    label: AnyElement,
    checked: bool,
    enabled: bool,
    label_toggles: bool,
    focus: Option<FocusHandle>,
    on_toggle: Option<ToggleHandler>,
}

impl CheckBox {
    /// `name` is what a screen reader calls the box that `label` stands beside.
    #[must_use]
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        label: impl IntoElement,
        checked: bool,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            label: label.into_any_element(),
            checked,
            enabled: true,
            label_toggles: true,
            focus: None,
            on_toggle: None,
        }
    }

    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Leaves clicks on the label to the links in it.
    #[must_use]
    pub const fn label_has_links(mut self, links: bool) -> Self {
        self.label_toggles = !links;
        self
    }

    /// Uses a focus handle the caller keeps.
    #[must_use]
    pub fn focus_handle(mut self, handle: FocusHandle) -> Self {
        self.focus = Some(handle);
        self
    }

    /// Runs with the state the user asked for.
    #[must_use]
    pub fn on_toggle(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for CheckBox {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (stroke, fill, ink) = if theme.system.high_contrast {
            (
                theme.palette.text,
                theme.palette.overlay,
                theme.palette.overlay,
            )
        } else if theme.appearance == Appearance::Dark {
            (
                dialog::CHECK_STROKE_DARK,
                dialog::CHECK_FILL_DARK,
                dialog::ACCENT_INK_DARK,
            )
        } else {
            (
                dialog::CHECK_STROKE_LIGHT,
                dialog::CHECK_FILL_LIGHT,
                dialog::ACCENT_INK_LIGHT,
            )
        };
        let accent = theme.accent;
        let radius = theme.corner(|corners| corners.small, dialog::CHECK_RADIUS);
        let checked = self.checked;
        let mark = div()
            .size(dialog::CHECK_SIZE)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius)
            .border_1()
            .border_color(if checked { accent } else { stroke })
            .bg(if checked { accent } else { fill })
            .when(checked, |mark| {
                mark.child(
                    IconView::new(IconRole::Check)
                        .size(dialog::CHECK_MARK_SIZE)
                        .color(ink),
                )
            });
        let handler = self.on_toggle.filter(|_| self.enabled);
        let press = handler.clone();
        let mut control = div()
            .id(self.id.clone())
            .role(Role::CheckBox)
            .aria_label(self.name)
            .aria_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            })
            .aria_disabled(!self.enabled)
            .relative()
            .flex_none()
            .child(mark)
            .when_some(press, |control, press| {
                control
                    .on_click(move |event: &ClickEvent, window, cx| {
                        if !matches!(event, ClickEvent::Keyboard(_)) {
                            press(!checked, window, cx);
                        }
                    })
                    .on_key_down({
                        let handler = handler.clone();
                        move |event: &KeyDownEvent, window, cx| {
                            if event.keystroke.key == "space"
                                && !event.keystroke.modifiers.modified()
                            {
                                cx.stop_propagation();
                                if !event.is_held
                                    && let Some(handler) = &handler
                                {
                                    handler(!checked, window, cx);
                                }
                            }
                        }
                    })
            });
        // The line of text and the box share their first line's middle.
        control = control.mt(dialog::CHECK_OFFSET);
        let stop = if self.enabled {
            let stop = FocusStop::new(control, radius);
            match self.focus {
                Some(handle) => stop.handle(handle),
                None => stop,
            }
            .into_any_element()
        } else {
            control.into_any_element()
        };
        div()
            .flex()
            .items_start()
            .gap(dialog::CHECK_GAP)
            .when(!self.enabled, |row| row.opacity(DISABLED_OPACITY))
            .child(stop)
            .child(
                div()
                    .id((self.id, "label"))
                    .min_w_0()
                    .flex_1()
                    .min_h(dialog::CHECK_SIZE)
                    .when_some(handler.filter(|_| self.label_toggles), |label, handler| {
                        label
                            .on_any_mouse_down(|_, window, _| window.prevent_default())
                            .on_click(move |_, window, cx| handler(!checked, window, cx))
                    })
                    .child(self.label),
            )
    }
}
