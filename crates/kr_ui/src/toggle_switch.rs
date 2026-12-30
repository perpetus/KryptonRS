//! Windows 11-style toggle switch matching KryptonUI's `SettingsStyle::Toggle`
//! (`settings_style.hpp:52-72`).
//!
//! Renders a compact `40×20` pill track inside a `40×30` hit box
//! (`SETTINGS.toggle_width` × `SETTINGS.toggle_min_height`) with explicit accent
//! fill and thumb ink, focus ring, hover/pressed feedback, and Space keyboard
//! activation. Enter is left to the surface, as in WinUI.
//!
//! With liquid glass on, the track and thumb are a [`GlassSwitch`], which can
//! also be dragged.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Bounds, ClickEvent, Div, ElementId, FocusHandle, IntoElement, KeyDownEvent,
    KeyboardButton, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, RenderOnce, Rgba, Role,
    SharedString, Stateful, Window, div, point, px, size,
};

use crate::glass_thumb::{GlassSwitch, SwitchColors};
use crate::glide::{Glide, paint_box};
use crate::tokens::glass_controls::{SWITCH_TRACK_OFF, THUMB};
use crate::tokens::motion::curves;
use crate::tokens::settings::SETTINGS;
use crate::{ActiveTheme as _, FocusRing, keyboard_focused, look::SwitchSizes};

type ToggleHandler = Rc<dyn Fn(bool, &mut Window, &mut App)>;

const KRYPTON: SwitchSizes = SwitchSizes {
    width: SETTINGS.toggle_width,
    height: px(20.0),
    thumb_width: px(12.0),
    thumb_height: px(12.0),
    inset: px(3.0),
    border: px(1.0),
};
/// WinUI's focus rectangle around a `ToggleSwitch`.
const FOCUS_RADIUS: Pixels = px(4.0);
const FOCUS_INLINE: Pixels = px(7.0);
const FOCUS_BLOCK: Pixels = px(3.0);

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
    tab_stop: bool,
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
            tab_stop: false,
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

    /// Lets Tab reach the switch with a focus handle of its own.
    #[must_use]
    pub const fn tab_stop(mut self) -> Self {
        self.tab_stop = true;
        self
    }

    /// Invoked with the desired next state (`!checked`) on click or Space.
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

        let look = theme.look_colors();
        let sizes = theme.pick(|style| style.switch, KRYPTON);
        let track_bg = if self.checked {
            fill_on
        } else {
            look.map_or_else(Rgba::default, |colors| colors.track.rest)
        };
        let track_border = if self.checked {
            fill_on
        } else {
            look.map_or(border_off, |colors| colors.track.border)
        };
        let thumb_color = look.map_or(if self.checked { thumb_on } else { thumb_off }, |colors| {
            colors.thumb
        });
        let glass_colors = theme.glass_controls().then(|| SwitchColors {
            off: look.map_or(SWITCH_TRACK_OFF, |colors| colors.track.rest),
            on: fill_on,
            thumb: look.map_or(THUMB, |colors| colors.thumb),
        });
        let hover_bg = look.map_or(theme.palette.button_hover, |colors| colors.track.hover);
        let off_left = sizes.inset;
        let on_left = sizes.width - sizes.inset - sizes.thumb_width - sizes.border * 2.0;
        let thumb_left = if self.checked { on_left } else { off_left };

        let checked = self.checked;
        let enabled = self.enabled;
        let id = self.id;
        let glass = glass_colors.map(|colors| {
            let id = (id.clone(), "toggle-glass");
            GlassSwitch::new(id, checked, sizes.height, colors, window, cx)
        });
        let width = if glass.is_some() {
            GlassSwitch::width(sizes.height)
        } else {
            sizes.width
        };
        let animate = cx.theme().animations_enabled(cx);
        let duration = cx.theme().duration(167.0);
        let mount_entity = window.use_keyed_state((id.clone(), "toggle-mount"), cx, |_, _| {
            (Cell::new(checked), Cell::new(false))
        });
        let (initial_checked, has_toggled) = mount_entity.read(cx);
        if checked != initial_checked.get() {
            has_toggled.set(true);
        }
        let should_animate = animate && has_toggled.get();
        let thumb_id = SharedString::from(format!("{id:?}-thumb-{checked}"));
        let on_click = self.on_toggle;
        let on_drag = on_click.clone().zip(glass.clone());
        let clicked = glass.clone();
        let focus = self.focus_handle.or_else(|| {
            self.tab_stop.then(|| {
                window
                    .use_keyed_state((id.clone(), "toggle-focus"), cx, |_, cx| cx.focus_handle())
                    .read(cx)
                    .clone()
                    .tab_stop(enabled)
            })
        });
        let ring = enabled
            && focus
                .as_ref()
                .is_some_and(|focus| keyboard_focused(focus, window));

        let thumb_top = (sizes.height - sizes.border * 2.0 - sizes.thumb_height) * 0.5;
        let thumb = div()
            .absolute()
            .top(thumb_top)
            .left(thumb_left)
            .w(sizes.thumb_width)
            .h(sizes.thumb_height)
            .rounded_full()
            .bg(thumb_color)
            .when_some(look, |thumb, colors| {
                if sizes.border > Pixels::ZERO {
                    thumb.border(sizes.border).border_color(colors.track.border)
                } else {
                    thumb.shadow_sm()
                }
            });

        div()
            .id(id)
            .role(Role::Switch)
            .aria_label(self.label)
            .when_some(focus, |el, handle| el.track_focus(&handle))
            .relative()
            .flex_none()
            .w(width)
            .min_h(SETTINGS.toggle_min_height)
            .flex()
            .items_center()
            .justify_end()
            .when(!enabled, |el| el.opacity(0.45))
            .when(enabled, |el| {
                el.cursor_pointer()
                    .on_click(move |event: &ClickEvent, window, cx| {
                        let entered = matches!(
                            event,
                            ClickEvent::Keyboard(key) if key.button == KeyboardButton::Enter
                        );
                        let dragged = !event.is_keyboard()
                            && clicked.as_ref().is_some_and(|glass| glass.dragged(cx));
                        if let Some(handler) = &on_click
                            && !entered
                            && !dragged
                        {
                            handler(!checked, window, cx);
                        }
                    })
                    // The release toggles; the press is spent here.
                    .on_key_down(|event: &KeyDownEvent, _, cx| {
                        if event.keystroke.key == "space" && !event.keystroke.modifiers.modified() {
                            cx.stop_propagation();
                        }
                    })
                    .when_some(on_drag, |el, (handler, glass)| {
                        draggable(el, checked, handler, glass)
                    })
            })
            .child(
                match &glass {
                    Some(glass) => div()
                        .relative()
                        .w(width)
                        .h(sizes.height)
                        .child(glass.view()),
                    None => div()
                        .relative()
                        .w(sizes.width)
                        .h(sizes.height)
                        .rounded(sizes.height * 0.5)
                        .border(sizes.border)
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
                            let mut thumb = thumb;
                            let style = thumb.style().clone();
                            let extent = size(sizes.thumb_width, sizes.thumb_height);
                            Glide::new(
                                thumb_id,
                                duration,
                                curves::ICON_PACK_SWAP.easing(),
                                move |progress, area, window, cx| {
                                    let left = start + (end - start) * progress;
                                    let at = Bounds::new(point(left, thumb_top), extent);
                                    paint_box(&style, at, area, window, cx);
                                },
                            )
                            .into_any_element()
                        } else {
                            thumb.into_any_element()
                        }),
                }
                .when(ring && look.is_some(), |track| {
                    track.child(FocusRing::new(sizes.height * 0.5))
                }),
            )
            .when(ring && look.is_none(), |el| {
                el.child(FocusRing::new(FOCUS_RADIUS).margin(FOCUS_INLINE, FOCUS_BLOCK))
            })
    }
}

/// Lets the pointer hold a glass thumb and drag it to the other side.
fn draggable(
    control: Stateful<Div>,
    checked: bool,
    handler: ToggleHandler,
    glass: GlassSwitch,
) -> Stateful<Div> {
    let held = glass.clone();
    let settle = Rc::new(move |window: &mut Window, cx: &mut App| {
        if let Some(side) = glass.release(cx)
            && side != checked
        {
            handler(side, window, cx);
        }
    });
    let outside = Rc::clone(&settle);
    control
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
            held.press(event.position.x, cx);
        })
        .on_mouse_up(MouseButton::Left, move |_: &MouseUpEvent, window, cx| {
            settle(window, cx);
        })
        .on_mouse_up_out(MouseButton::Left, move |_: &MouseUpEvent, window, cx| {
            outside(window, cx);
        })
}
