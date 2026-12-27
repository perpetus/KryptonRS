//! WinUI's default `ColorPicker` without alpha: the hue and saturation square
//! with its preview, the value slider, and the RGB, HSV and hex fields.

mod hsv;
mod spectrum;

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, DispatchPhase, Entity, FocusHandle, Focusable as _,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render,
    Role, SharedString, Subscription, WeakEntity, Window, canvas, div, px,
};
use kr_i18n::t;

use crate::{
    ActiveTheme as _, ComboBox, ComboBoxItem, FocusRing, NativeSlider, TextInput, TextInputPolicy,
    TextInputScope, TextInputVariant, Theme,
    color::argb,
    keyboard_focused,
    tokens::{
        boost_editor::text_box,
        native_controls::{
            CONTROL_RADIUS, CONTROL_STROKE, TEXT_LINE, TEXT_SIZE, color_picker as tokens,
        },
    },
};
use hsv::{Hsv, MAX_HUE, needs_light_mark, opaque};

type ChangeHandler = Rc<dyn Fn([u8; 3], &mut Window, &mut App)>;

/// Ctrl with an arrow key moves this many units.
const LARGE_STEP: f32 = 10.0;

/// Which channels the three number fields show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Model {
    #[default]
    Rgb,
    Hsv,
}

/// One editable field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Red,
    Green,
    Blue,
    Hue,
    Saturation,
    Value,
    Hex,
}

impl Field {
    const ALL: [Self; 7] = [
        Self::Red,
        Self::Green,
        Self::Blue,
        Self::Hue,
        Self::Saturation,
        Self::Value,
        Self::Hex,
    ];

    const fn id(self) -> &'static str {
        match self {
            Self::Red => "color-picker-red",
            Self::Green => "color-picker-green",
            Self::Blue => "color-picker-blue",
            Self::Hue => "color-picker-hue",
            Self::Saturation => "color-picker-saturation",
            Self::Value => "color-picker-value",
            Self::Hex => "color-picker-hex",
        }
    }

    const fn label(self) -> fn() -> SharedString {
        match self {
            Self::Red => || t!("color-picker-red"),
            Self::Green => || t!("color-picker-green"),
            Self::Blue => || t!("color-picker-blue"),
            Self::Hue => || t!("color-picker-hue"),
            Self::Saturation => || t!("color-picker-saturation"),
            Self::Value => || t!("color-picker-value"),
            Self::Hex => || t!("color-picker-hex"),
        }
    }

    const fn shown_in(self, model: Model) -> bool {
        match self {
            Self::Red | Self::Green | Self::Blue => matches!(model, Model::Rgb),
            Self::Hue | Self::Saturation | Self::Value => matches!(model, Model::Hsv),
            Self::Hex => false,
        }
    }

    /// Longest text the field takes.
    const fn max_length(self) -> usize {
        if matches!(self, Self::Hex) { 7 } else { 3 }
    }

    fn text(self, hsv: Hsv, [r, g, b]: [u8; 3]) -> String {
        match self {
            Self::Red => r.to_string(),
            Self::Green => g.to_string(),
            Self::Blue => b.to_string(),
            Self::Hue => format!("{:.0}", hsv.h),
            Self::Saturation => format!("{:.0}", hsv.s * 100.0),
            Self::Value => format!("{:.0}", hsv.v * 100.0),
            Self::Hex => format!("#{r:02X}{g:02X}{b:02X}"),
        }
    }

    /// The colour after typing `text`, or nothing while it isn't valid.
    fn parse(self, text: &str, hsv: Hsv, [r, g, b]: [u8; 3]) -> Option<Hsv> {
        if self == Self::Hex {
            let digits = text.strip_prefix('#').unwrap_or(text);
            if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return None;
            }
            let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
            return Some(keep_hue(hsv, [r, g, b]));
        }
        let number: u16 = text.trim().parse().ok()?;
        let percent = || (number <= 100).then(|| f32::from(number) / 100.0);
        let channel = || u8::try_from(number).ok();
        Some(match self {
            Self::Red => keep_hue(hsv, [channel()?, g, b]),
            Self::Green => keep_hue(hsv, [r, channel()?, b]),
            Self::Blue => keep_hue(hsv, [r, g, channel()?]),
            Self::Hue => Hsv {
                h: Some(f32::from(number)).filter(|hue| *hue <= MAX_HUE)?,
                ..hsv
            },
            Self::Saturation => Hsv {
                s: percent()?,
                ..hsv
            },
            Self::Value => Hsv {
                v: percent()?,
                ..hsv
            },
            Self::Hex => return None,
        })
    }
}

/// Greys have no hue and black no saturation; those keep what was chosen.
fn keep_hue(current: Hsv, rgb: [u8; 3]) -> Hsv {
    let mut next = Hsv::from_rgb(rgb);
    if next.v <= 0.0 {
        next.s = current.s;
    }
    if next.s <= 0.0 || next.v <= 0.0 {
        next.h = current.h;
    }
    next
}

/// A colour picker over one opaque colour.
pub struct ColorPicker {
    hsv: Hsv,
    model: Model,
    fields: [(Field, Entity<TextInput>); 7],
    spectrum_focus: FocusHandle,
    slider_focus: FocusHandle,
    model_focus: FocusHandle,
    spectrum: Rc<Cell<Bounds<Pixels>>>,
    dragging: bool,
    hovered: bool,
    on_change: ChangeHandler,
    blurs: Vec<Subscription>,
}

impl ColorPicker {
    /// `on_change` runs with each colour the user picks, never for [`Self::new`].
    pub fn new(
        color: [u8; 3],
        on_change: impl Fn([u8; 3], &mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        let hsv = Hsv::from_rgb(color);
        let picker = cx.weak_entity();
        let fields = Field::ALL.map(|field| {
            let picker = picker.clone();
            let input = cx.new(|cx| {
                let mut input = TextInput::new(field.id(), SharedString::default(), cx);
                input.set_label_provider(field.label(), cx);
                input.set_variant(TextInputVariant::Bare, cx);
                input.set_policy(
                    TextInputPolicy {
                        scope: if field == Field::Hex {
                            TextInputScope::Default
                        } else {
                            TextInputScope::Number
                        },
                        ..TextInputPolicy::numeric()
                    },
                    cx,
                );
                input.set_value(field.text(hsv, color), cx);
                input.on_change(move |text, window, cx| {
                    let text = text.to_owned();
                    let picker = picker.clone();
                    // The field is still being updated here.
                    window.defer(cx, move |window, cx| {
                        drop(picker.update(cx, |picker, cx| {
                            picker.typed(field, &text, window, cx);
                        }));
                    });
                });
                input
            });
            // The shared focus record keeps the tab stop.
            drop(input.read(cx).focus_handle(cx).tab_stop(true));
            (field, input)
        });
        Self {
            hsv,
            model: Model::Rgb,
            fields,
            spectrum_focus: cx.focus_handle().tab_stop(true),
            slider_focus: cx.focus_handle().tab_stop(true),
            model_focus: cx.focus_handle().tab_stop(true),
            spectrum: Rc::default(),
            dragging: false,
            hovered: false,
            on_change: Rc::new(on_change),
            blurs: Vec::new(),
        }
    }

    /// The control that takes focus when the picker opens.
    #[must_use]
    pub fn first_focus(&self) -> FocusHandle {
        self.spectrum_focus.clone()
    }

    /// Restores a field's text when it loses focus in `window`.
    pub fn watch_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handles = self
            .fields
            .each_ref()
            .map(|(_, input)| input.read(cx).focus_handle(cx));
        self.blurs = handles
            .iter()
            .map(|handle| {
                cx.on_blur(handle, window, |picker, _, cx| {
                    picker.write_fields(None, cx);
                })
            })
            .collect();
    }

    fn write_fields(&self, except: Option<Field>, cx: &mut Context<Self>) {
        let rgb = self.hsv.rgb();
        for (field, input) in &self.fields {
            if Some(*field) != except {
                let text = field.text(self.hsv, rgb);
                input.update(cx, |input, cx| input.set_value(text, cx));
            }
        }
    }

    fn typed(&mut self, field: Field, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((end, _)) = text.char_indices().nth(field.max_length()) {
            let kept = text.get(..end).unwrap_or_default().to_owned();
            if let Some((_, input)) = self.fields.iter().find(|(other, _)| *other == field) {
                input.update(cx, |input, cx| input.set_value_notifying(kept, window, cx));
            }
            return;
        }
        if let Some(next) = field.parse(text, self.hsv, self.hsv.rgb()) {
            self.choose(next, Some(field), window, cx);
        }
    }

    fn choose(
        &mut self,
        next: Hsv,
        source: Option<Field>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.hsv == next {
            return;
        }
        let before = self.hsv.rgb();
        self.hsv = next;
        self.write_fields(source, cx);
        cx.notify();
        let color = next.rgb();
        if color != before {
            let changed = Rc::clone(&self.on_change);
            changed(color, window, cx);
        }
    }

    fn point_at(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let bounds = self.spectrum.get();
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        let x = (f32::from(position.x - bounds.origin.x) / width).clamp(0.0, 1.0);
        let y = (f32::from(position.y - bounds.origin.y) / height).clamp(0.0, 1.0);
        let next = Hsv {
            h: x * MAX_HUE,
            s: 1.0 - y,
            ..self.hsv
        };
        self.choose(next, None, window, cx);
    }

    /// Arrow keys step the hue along the square and the saturation up it, and
    /// wrap at its edges.
    fn spectrum_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let step = if event.keystroke.modifiers.control {
            LARGE_STEP
        } else {
            1.0
        };
        let wrap = |value: f32, delta: f32, max: f32| {
            let value = value.round();
            if delta < 0.0 && value <= 0.0 {
                max
            } else if delta > 0.0 && value >= max {
                0.0
            } else {
                (value + delta).clamp(0.0, max)
            }
        };
        let hue = |delta| Hsv {
            h: wrap(self.hsv.h, delta, MAX_HUE),
            ..self.hsv
        };
        let saturation = |delta| Hsv {
            s: wrap(self.hsv.s * 100.0, delta, 100.0) / 100.0,
            ..self.hsv
        };
        let next = match event.keystroke.key.as_str() {
            "left" => hue(-step),
            "right" => hue(step),
            "up" => saturation(step),
            "down" => saturation(-step),
            _ => return,
        };
        cx.stop_propagation();
        self.choose(next, None, window, cx);
    }

    fn selection(&self, window: &Window) -> AnyElement {
        let light = needs_light_mark(self.hsv.bright().rgb());
        let (mark, focus) = if light {
            (argb(0xFFFF_FFFF), argb(0xFF00_0000))
        } else {
            (argb(0xFF00_0000), argb(0xFFFF_FFFF))
        };
        let x = self.hsv.h / MAX_HUE * tokens::SPECTRUM;
        let y = (1.0 - self.hsv.s) * tokens::SPECTRUM;
        div()
            .absolute()
            .left(px(x - tokens::SELECTION / 2.0))
            .top(px(y - tokens::SELECTION / 2.0))
            .size(px(tokens::SELECTION))
            .child(
                div()
                    .size_full()
                    .rounded_full()
                    .border(tokens::SELECTION_STROKE)
                    .border_color(mark)
                    .when(self.hovered && !self.dragging, |ellipse| {
                        ellipse.opacity(tokens::SELECTION_HOVER_OPACITY)
                    }),
            )
            .when(keyboard_focused(&self.spectrum_focus, window), |panel| {
                panel.child(
                    div()
                        .absolute()
                        .inset(-tokens::SELECTION_STROKE)
                        .rounded_full()
                        .border(tokens::SELECTION_STROKE)
                        .border_color(focus),
                )
            })
            .into_any_element()
    }

    /// While the square is pressed, follows the pointer anywhere in the window.
    fn tracker(picker: WeakEntity<Self>) -> AnyElement {
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let moves = picker.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        drop(moves.update(cx, |picker, cx| {
                            if event.pressed_button == Some(MouseButton::Left) {
                                picker.point_at(event.position, window, cx);
                            } else {
                                picker.dragging = false;
                                cx.notify();
                            }
                        }));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        drop(picker.update(cx, |picker, cx| {
                            picker.dragging = false;
                            cx.notify();
                        }));
                    }
                });
            },
        )
        .absolute()
        .size_0()
        .into_any_element()
    }

    fn spectrum_view(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> AnyElement {
        let radius = theme.corner(|corners| corners.button, CONTROL_RADIUS);
        let stroke = CONTROL_STROKE.get(theme.appearance);
        let measured = Rc::clone(&self.spectrum);
        let square = div()
            .id("color-picker-spectrum")
            .role(Role::Slider)
            .aria_label(t!("color-picker-spectrum"))
            .aria_value(Field::Hex.text(self.hsv, self.hsv.rgb()))
            .track_focus(&self.spectrum_focus)
            .relative()
            .flex_none()
            .size(px(tokens::SPECTRUM))
            .overflow_hidden()
            .child(
                canvas(
                    move |bounds, _, _| {
                        measured.set(bounds);
                        bounds
                    },
                    move |_, bounds, window, _| spectrum::paint(bounds, radius, window),
                )
                .absolute()
                .inset_0(),
            )
            .child(self.selection(window))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(radius)
                    .border_1()
                    .border_color(stroke),
            )
            .on_hover(cx.listener(|picker, over, _, cx| {
                picker.hovered = *over;
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|picker, event: &MouseDownEvent, window, cx| {
                    picker.dragging = true;
                    picker.point_at(event.position, window, cx);
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(Self::spectrum_key));
        div()
            .flex()
            .flex_none()
            .gap(tokens::PREVIEW_GAP)
            .mb(px(tokens::SPECTRUM_BOTTOM))
            .child(square)
            .child(
                div()
                    .flex_none()
                    .w(tokens::PREVIEW_WIDTH)
                    .h(px(tokens::SPECTRUM))
                    .rounded(radius)
                    .border_1()
                    .border_color(stroke)
                    .bg(opaque(self.hsv.rgb())),
            )
            .into_any_element()
    }

    fn model_box(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> AnyElement {
        let picker = cx.weak_entity();
        let combo = ComboBox::new(
            "color-picker-model",
            t!("color-picker-model"),
            [t!("color-picker-rgb"), t!("color-picker-hsv")]
                .into_iter()
                .map(ComboBoxItem::option)
                .collect(),
        )
        .width(tokens::FIELD_WIDTH)
        .focus_handle(self.model_focus.clone())
        .selected(Some(usize::from(self.model == Model::Hsv)))
        .on_select(move |index, _, cx| {
            drop(picker.update(cx, |picker, cx| {
                picker.model = if index == 0 { Model::Rgb } else { Model::Hsv };
                cx.notify();
            }));
        });
        div()
            .relative()
            .child(combo)
            .when(keyboard_focused(&self.model_focus, window), |field| {
                field.child(FocusRing::new(
                    theme.corner(|corners| corners.button, CONTROL_RADIUS),
                ))
            })
            .into_any_element()
    }

    fn text_field(input: &Entity<TextInput>, width: Pixels, theme: &Theme) -> AnyElement {
        div()
            .flex()
            .flex_none()
            .items_center()
            .w(width)
            .h(px(tokens::FIELD_HEIGHT))
            .pl(text_box::PADDING_LEFT)
            .pr(text_box::PADDING_RIGHT)
            .rounded(theme.corner(|corners| corners.field, text_box::RADIUS))
            .border_1()
            .border_color(CONTROL_STROKE.get(theme.appearance))
            .bg(crate::tokens::native_controls::button::FILL.get(theme.appearance))
            .child(input.clone())
            .into_any_element()
    }
}

impl Render for ColorPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let picker = cx.weak_entity();
        let slider = NativeSlider::new(
            "color-picker-brightness",
            t!("color-picker-brightness"),
            (self.hsv.v * 100.0).round(),
            self.slider_focus.clone(),
        )
        .gradient(argb(0xFF00_0000), opaque(self.hsv.bright().rgb()))
        .on_change(move |value, window, cx| {
            drop(picker.update(cx, |picker, cx| {
                let next = Hsv {
                    v: value / 100.0,
                    ..picker.hsv
                };
                picker.choose(next, None, window, cx);
            }));
        });
        let hex = self
            .fields
            .iter()
            .find(|(field, _)| *field == Field::Hex)
            .map(|(_, input)| Self::text_field(input, tokens::HEX_WIDTH, theme));
        let channels = self
            .fields
            .iter()
            .filter(|(field, _)| field.shown_in(self.model))
            .map(|(field, input)| {
                div()
                    .flex()
                    .items_center()
                    .gap(tokens::LABEL_GAP)
                    .mt(px(tokens::FIELD_GAP))
                    .child(Self::text_field(input, tokens::FIELD_WIDTH, theme))
                    .child(field.label()())
            });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(tokens::WIDTH))
            .py(px(tokens::PADDING_BLOCK))
            .text_size(TEXT_SIZE)
            .line_height(TEXT_LINE)
            .child(self.spectrum_view(theme, window, cx))
            .child(
                div()
                    .flex_none()
                    .mb(px(tokens::SLIDER_BOTTOM))
                    .child(slider),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(self.model_box(theme, window, cx))
                    .children(hex),
            )
            .children(channels)
            .child(div().flex_none().h(px(tokens::ENTRIES_BOTTOM)))
            .when(self.dragging, |root| {
                root.child(Self::tracker(cx.weak_entity()))
            })
    }
}
