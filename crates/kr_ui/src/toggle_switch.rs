//! Windows 11-style toggle switch matching KryptonUI's `SettingsStyle::Toggle`
//! (`settings_style.hpp:52-72`).
//!
//! Renders a compact `40×20` pill track inside a `40×30` hit box
//! (`SETTINGS.toggle_width` × `SETTINGS.toggle_min_height`) with explicit accent
//! fill and thumb ink, focus ring, hover/pressed feedback, and Space/Enter
//! keyboard activation.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, App, ClickEvent, ElementId, FocusHandle, IntoElement,
    KeyDownEvent, Pixels, RenderOnce, Rgba, Role, SharedString, Window, div, px,
};

use crate::ActiveTheme as _;
use crate::tokens::motion::curves;
use crate::tokens::settings::SETTINGS;

type ToggleHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

const TRACK_HEIGHT: Pixels = px(20.0);
const TRACK_RADIUS: Pixels = px(10.0);
const THUMB_SIZE: Pixels = px(12.0);
const THUMB_SIZE_HOVER: Pixels = px(14.0);
const THUMB_INSET: Pixels = px(3.0);
const BORDER_WIDTH: Pixels = px(1.0);

/// Windows 11-style on/off switch element (`ToggleSwitch`).
#[derive(IntoElement)]
pub struct ToggleSwitch {
    id: ElementId,
    label: SharedString,
    checked: bool,
    enabled: bool,
    fill_on: Option<Rgba>,
    thumb_on: Option<Rgba>,
    border_off: Option<Rgba>,
    thumb_off: Option<Rgba>,
    focus_handle: Option<FocusHandle>,
    on_toggle: Option<ToggleHandler>,
}

impl ToggleSwitch {
    /// Creates a switch with a stable `id`, screen-reader `label`, and `checked` state.
    #[must_use]
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, checked: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            checked,
            enabled: true,
            fill_on: None,
            thumb_on: None,
            border_off: None,
            thumb_off: None,
            focus_handle: None,
            on_toggle: None,
        }
    }

    /// Enables or disables interaction.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Overrides the track fill colour when checked (defaults to `theme.accent`).
    #[must_use]
    pub const fn fill_on(mut self, color: Rgba) -> Self {
        self.fill_on = Some(color);
        self
    }

    /// Overrides the thumb colour when checked (defaults to `SETTINGS.accent_light_text`).
    #[must_use]
    pub const fn thumb_on(mut self, color: Rgba) -> Self {
        self.thumb_on = Some(color);
        self
    }

    /// Overrides the border colour when unchecked.
    #[must_use]
    pub const fn border_off(mut self, color: Rgba) -> Self {
        self.border_off = Some(color);
        self
    }

    /// Overrides the thumb colour when unchecked.
    #[must_use]
    pub const fn thumb_off(mut self, color: Rgba) -> Self {
        self.thumb_off = Some(color);
        self
    }

    /// Attaches an external [`FocusHandle`] so callers can restore keyboard focus.
    #[must_use]
    pub fn focus_handle(mut self, handle: FocusHandle) -> Self {
        self.focus_handle = Some(handle);
        self
    }

    /// Invoked with the desired next state (`!checked`) on click, Space, or Enter.
    #[must_use]
    pub fn on_toggle(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ToggleSwitch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let fill_on = self.fill_on.unwrap_or(theme.accent);
        let thumb_on = self.thumb_on.unwrap_or(SETTINGS.accent_light_text);
        let border_off = self.border_off.unwrap_or(theme.palette.text_muted);
        let thumb_off = self.thumb_off.unwrap_or(theme.palette.text_muted);

        let track_bg = if self.checked {
            fill_on
        } else {
            Rgba::default()
        };
        let track_border = if self.checked { fill_on } else { border_off };
        let thumb_color = if self.checked { thumb_on } else { thumb_off };
        let off_left = THUMB_INSET;
        let on_left = SETTINGS.toggle_width - THUMB_INSET - THUMB_SIZE - BORDER_WIDTH * 2.0;
        let thumb_left = if self.checked { on_left } else { off_left };

        let checked = self.checked;
        let enabled = self.enabled;
        let id = self.id;
        let animate = cx.theme().animations_enabled(cx);
        let duration = cx.theme().duration(167.0);
        let hover_bg = cx.theme().palette.button_hover;
        let mount_entity = window.use_keyed_state((id.clone(), "toggle-mount"), cx, |_, _| {
            (Cell::new(checked), Cell::new(false))
        });
        let (initial_checked, has_toggled) = mount_entity.read(cx);
        if checked != initial_checked.get() {
            has_toggled.set(true);
        }
        let should_animate = animate && has_toggled.get();
        let thumb_id = SharedString::from(format!("{id:?}-thumb-{checked}"));
        let on_click = self.on_toggle.clone();
        let on_key = self.on_toggle;

        let thumb = div()
            .absolute()
            .top((TRACK_HEIGHT - BORDER_WIDTH * 2.0 - THUMB_SIZE) * 0.5)
            .left(thumb_left)
            .w(THUMB_SIZE)
            .h(THUMB_SIZE)
            .rounded(THUMB_SIZE_HOVER * 0.5)
            .bg(thumb_color);

        div()
            .id(id)
            .role(Role::Switch)
            .aria_label(self.label)
            .when_some(self.focus_handle, |el, handle| el.track_focus(&handle))
            .flex_none()
            .w(SETTINGS.toggle_width)
            .min_h(SETTINGS.toggle_min_height)
            .flex()
            .items_center()
            .justify_end()
            .when(!enabled, |el| el.opacity(0.45))
            .when(enabled, |el| {
                el.cursor_pointer()
                    .on_click(move |_: &ClickEvent, window, cx| {
                        if let Some(handler) = &on_click {
                            handler(!checked, window, cx);
                        }
                    })
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "space" | "enter") {
                            cx.stop_propagation();
                            if let Some(handler) = &on_key {
                                handler(!checked, window, cx);
                            }
                        }
                    })
            })
            .child(
                div()
                    .relative()
                    .w(SETTINGS.toggle_width)
                    .h(TRACK_HEIGHT)
                    .rounded(TRACK_RADIUS)
                    .border(BORDER_WIDTH)
                    .border_color(track_border)
                    .bg(track_bg)
                    .when(enabled, |el| {
                        el.hover(move |s| {
                            if checked {
                                s.opacity(0.9)
                            } else {
                                s.bg(hover_bg)
                            }
                        })
                    })
                    .child(if should_animate {
                        let start = if checked { off_left } else { on_left };
                        let end = thumb_left;
                        thumb
                            .with_animation(
                                thumb_id,
                                Animation::new(duration)
                                    .with_easing(curves::ICON_PACK_SWAP.easing()),
                                move |el, delta| el.left(start + (end - start) * delta),
                            )
                            .into_any_element()
                    } else {
                        thumb.into_any_element()
                    }),
            )
    }
}
