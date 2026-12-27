//! The Boost colour palette as natively (`BoostEditor::Build`,
//! `BuildPaletteInput` and `ArrangePalette`): a hue-wheel frame around a tile
//! of dots, the saturation orbit, the workspace-colours star and the two
//! colour knobs. A press picks the knob under it; a drag past the threshold
//! moves that knob, or the background knob, and a click moves the background
//! knob to the pointer.

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, Bounds, Context, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Window, canvas,
    div, img, px, svg,
};
use kr_core::{
    core::{color::Color, geometry::Point},
    metrics::boost as metrics,
    model::boost::{BoostDraft, BoostPaletteState, make_boost_palette},
    presentation::boost::{BoostColorPoint, boost_points, hit_boost_point, move_boost_point},
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, FocusRing, IconRole, IconView, keyboard_focused,
    tokens::boost_editor::{self as tokens, BoostPalette},
};

use crate::chrome::backdrop::core_color_to_rgba;

use super::{super::focus::keep_space, BoostEditor, ColorRole, Section, activates};

/// Hue wheel behind the palette, one pixel per DIP (`ThemePattern::HueWheel`).
const FRAME: &str = "textures/boost-palette.png";
/// Consolas middle dots at the native six-DIP size and line height.
const DOTS: &str = "icons/boost-palette-dots.svg";

/// Side of the palette's inner canvas, inside the frame.
const fn canvas_side() -> f32 {
    metrics::PALETTE_SIZE - 2.0 * metrics::PALETTE_PADDING
}

#[derive(Clone, Copy)]
struct Drag {
    start: gpui::Point<Pixels>,
    last: gpui::Point<Pixels>,
    target: BoostColorPoint,
    hit: bool,
    offset: Point,
    dragged: bool,
}

/// The palette's hue state and the pointer interaction that owns it.
pub(super) struct Palette {
    canvas: Rc<Cell<Bounds<Pixels>>>,
    state: BoostPaletteState,
    /// Background and foreground the state was last derived from.
    colors: Option<(Color, Color)>,
    drag: Option<Drag>,
}

impl Palette {
    pub(super) fn new(draft: &BoostDraft) -> Self {
        Self {
            canvas: Rc::default(),
            state: make_boost_palette(draft),
            colors: Some((draft.background, draft.foreground)),
            drag: None,
        }
    }

    /// Re-derives the hue state when the colours changed elsewhere.
    pub(super) fn sync(&mut self, draft: &BoostDraft) {
        if self.colors != Some((draft.background, draft.foreground)) {
            self.state = make_boost_palette(draft);
            self.colors = Some((draft.background, draft.foreground));
        }
    }

    pub(super) const fn state(&self) -> BoostPaletteState {
        self.state
    }

    pub(super) const fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub(super) fn cancel(&mut self) {
        self.drag = None;
    }

    fn point(&self, position: gpui::Point<Pixels>) -> Option<Point> {
        let bounds = self.canvas.get();
        let side = f32::from(bounds.size.width);
        (side > 0.0).then(|| Point {
            x: f32::from(position.x - bounds.origin.x) / side,
            y: f32::from(position.y - bounds.origin.y) / side,
        })
    }

    fn press(&mut self, position: gpui::Point<Pixels>) -> bool {
        let Some(at) = self.point(position) else {
            return false;
        };
        let hit = hit_boost_point(&self.state, at);
        let offset = hit.map_or_else(Point::default, |target| {
            let points = boost_points(&self.state);
            let center = match target {
                BoostColorPoint::Background => points.background,
                BoostColorPoint::Foreground => points.foreground,
            };
            Point {
                x: center.x - at.x,
                y: center.y - at.y,
            }
        });
        self.drag = Some(Drag {
            start: position,
            last: position,
            target: hit.unwrap_or(BoostColorPoint::Background),
            hit: hit.is_some(),
            offset,
            dragged: false,
        });
        true
    }

    /// Moves the dragged knob; true when the draft changed.
    pub(super) fn drag_to(
        &mut self,
        position: gpui::Point<Pixels>,
        draft: &mut BoostDraft,
    ) -> bool {
        let Some(drag) = &mut self.drag else {
            return false;
        };
        if drag.last == position {
            return false;
        }
        drag.last = position;
        let travel =
            f32::from(position.x - drag.start.x).hypot(f32::from(position.y - drag.start.y));
        if !drag.dragged && travel < tokens::DRAG_THRESHOLD {
            return false;
        }
        drag.dragged = true;
        let (target, offset) = (drag.target, drag.offset);
        let Some(at) = self.point(position) else {
            return false;
        };
        let changed = move_boost_point(
            &mut self.state,
            draft,
            target,
            Point {
                x: at.x + offset.x,
                y: at.y + offset.y,
            },
        );
        self.colors = Some((draft.background, draft.foreground));
        changed
    }

    /// Ends the press; a click without a drag moves the knob it hit, or the
    /// background knob, to the pointer. True when the draft changed.
    pub(super) fn release(
        &mut self,
        position: gpui::Point<Pixels>,
        draft: &mut BoostDraft,
    ) -> bool {
        let mut changed = self.drag_to(position, draft);
        let Some(drag) = self.drag.take() else {
            return changed;
        };
        if !drag.dragged
            && let Some(at) = self.point(position)
        {
            let (target, offset) = if drag.hit {
                (drag.target, drag.offset)
            } else {
                (BoostColorPoint::Background, Point::default())
            };
            changed |= move_boost_point(
                &mut self.state,
                draft,
                target,
                Point {
                    x: at.x + offset.x,
                    y: at.y + offset.y,
                },
            );
            self.colors = Some((draft.background, draft.foreground));
        }
        changed
    }
}

pub(super) fn render(
    editor: &BoostEditor,
    colors: &BoostPalette,
    window: &Window,
    cx: &Context<BoostEditor>,
) -> AnyElement {
    let theme = cx.theme();
    let draft = &editor.draft;
    let state = editor.palette.state();
    let points = boost_points(&state);
    let side = canvas_side();
    let canvas_bounds = Rc::clone(&editor.palette.canvas);
    let framed = draft.enabled && draft.color_enabled && !draft.auto_theme;
    let rim = theme.search.text;
    let knob = |role: ColorRole, center: Point, diameter: f32| {
        let (id, label, color, fallback) = match role {
            ColorRole::Background => (
                "boost-background-color",
                t!("boost-page-background-color"),
                draft.background,
                colors.default_background,
            ),
            ColorRole::Foreground => (
                "boost-text-color",
                t!("boost-text-color"),
                draft.foreground,
                colors.default_foreground,
            ),
        };
        let focus = editor.stops.handle(id, cx);
        let fill = if color.a() == 0 {
            fallback
        } else {
            core_color_to_rgba(color)
        };
        div()
            .id(id)
            .role(gpui::Role::Button)
            .aria_label(label)
            .track_focus(&focus)
            .on_key_down(
                cx.listener(move |editor, event: &KeyDownEvent, window, cx| {
                    if activates(event) {
                        cx.stop_propagation();
                        editor.toggle_section(Section::Color(role), window, cx);
                    }
                }),
            )
            .absolute()
            .left(px(center.x * side - diameter / 2.0))
            .top(px(center.y * side - diameter / 2.0))
            .size(px(diameter))
            .rounded_full()
            .border(tokens::KNOB_BORDER)
            .border_color(rim)
            .bg(fill)
            .child(editor.flyout.probe(Section::Color(role)))
            .when(keyboard_focused(&focus, window), |knob| {
                // The ring is placed inside the knob's own border.
                let margin =
                    kr_ui::tokens::native_controls::focus::BUTTON_MARGIN + tokens::KNOB_BORDER;
                knob.child(FocusRing::new(px(diameter / 2.0)).margin(margin, margin))
            })
    };
    let orbit = metrics::ORBIT_SIZE * state.saturation;
    let hover = theme.palette.button_hover;
    let pressed = theme.palette.button_pressed;
    let star = metrics::FOREGROUND_KNOB;
    let accent_focus = editor.stops.handle("boost-accent", cx);
    let accent = div()
        .id("boost-accent")
        .track_focus(&accent_focus)
        .on_key_down(keep_space)
        .role(gpui::Role::Button)
        .aria_label(t!("boost-workspace-colors"))
        .absolute()
        .left(px((side - star) / 2.0))
        .top_0()
        .size(px(star))
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme.corner(|corners| corners.button, tokens::RADIUS))
        .bg(colors.tile)
        .hover(move |button| button.bg(hover))
        .active(move |button| button.bg(pressed))
        .opacity(if draft.auto_theme {
            1.0
        } else {
            tokens::OFF_OPACITY
        })
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|editor, _, window, cx| editor.toggle_workspace_colors(window, cx)))
        .child(
            IconView::new(IconRole::Sparkles)
                .size(tokens::ICON_SIZE)
                .color(colors.text),
        )
        .when(keyboard_focused(&accent_focus, window), |button| {
            button.child(FocusRing::new(
                theme.corner(|corners| corners.button, tokens::RADIUS),
            ))
        });
    div()
        .id("boost-palette")
        .role(gpui::Role::Slider)
        .aria_label(t!("boost-text-and-accent-colors"))
        .relative()
        .flex_none()
        .size(px(metrics::PALETTE_SIZE))
        .p(px(metrics::PALETTE_PADDING))
        .rounded(theme.corner(|corners| corners.button, tokens::PALETTE_RADIUS))
        .overflow_hidden()
        .when(!framed, |palette| palette.bg(colors.header))
        .when(framed, |palette| {
            palette.child(img(FRAME).absolute().inset_0().size_full())
        })
        .child(
            div()
                .relative()
                .size(px(side))
                .rounded(theme.corner(|corners| corners.button, tokens::RADIUS))
                .overflow_hidden()
                .bg(colors.tile)
                .child(
                    canvas(move |area, _, _| canvas_bounds.set(area), |_, (), _, _| {})
                        .absolute()
                        .inset_0(),
                )
                .child(
                    svg()
                        .path(DOTS)
                        .text_color(colors.dots)
                        .absolute()
                        .top_0()
                        .left_0()
                        .size(px(side)),
                )
                .child(
                    div()
                        .absolute()
                        .left(px((side - orbit) / 2.0))
                        .top(px((side - orbit) / 2.0))
                        .size(px(orbit))
                        .rounded_full()
                        .border(px(metrics::BORDER_WIDTH))
                        .border_color(theme.search.border),
                )
                .child(accent)
                .child(knob(
                    ColorRole::Background,
                    points.background,
                    metrics::BACKGROUND_KNOB,
                ))
                .child(knob(
                    ColorRole::Foreground,
                    points.foreground,
                    metrics::FOREGROUND_KNOB,
                )),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|editor, event: &MouseDownEvent, _, cx| {
                editor.header = None;
                if editor.palette.press(event.position) {
                    cx.stop_propagation();
                    cx.notify();
                }
            }),
        )
        .into_any_element()
}
