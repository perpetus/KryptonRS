//! The highlight of a row or a button under the pointer, which fades in and
//! out.
//!
//! The fill is a small view of its own size, so a fade redraws the fill and not
//! the list or bar around it.

mod level;
mod link;

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::prelude::*;
use gpui::{
    App, Context, Corners, DispatchPhase, Entity, HitboxBehavior, IntoElement, MouseButton,
    MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, RenderOnce, Rgba,
    StyleRefinement, Window, canvas, div, px,
};

use crate::{ActiveTheme as _, Theme, color::mix, tokens::tabs::TAB_HOVER};

pub(crate) use level::Level;
pub use link::HoverLink;
use link::Pointer;

/// The background of the positioned element it is the first child of. The
/// element needs an id and must not paint a background or a border itself.
#[derive(IntoElement)]
pub struct HoverFill {
    paint: FillPaint,
    link: Option<HoverLink>,
}

#[derive(Clone, Copy, PartialEq)]
struct FillPaint {
    base: Rgba,
    hover: Rgba,
    pressed: Option<Rgba>,
    corners: Corners<Pixels>,
    border: Pixels,
    border_color: Rgba,
    /// A button answers faster than a row, which the pointer sweeps across.
    button: bool,
    enabled: bool,
}

const CLEAR: Rgba = Rgba {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0.0,
};

impl HoverFill {
    /// A row's fill, which shows `hover` under the pointer and nothing
    /// otherwise.
    #[must_use]
    pub const fn new(hover: Rgba, radius: Pixels) -> Self {
        Self {
            paint: FillPaint {
                base: CLEAR,
                hover,
                pressed: None,
                corners: Corners {
                    top_left: radius,
                    top_right: radius,
                    bottom_right: radius,
                    bottom_left: radius,
                },
                border: px(0.0),
                border_color: CLEAR,
                button: false,
                enabled: true,
            },
            link: None,
        }
    }

    /// A button's fill, which shows `hover` under the pointer and nothing
    /// otherwise.
    #[must_use]
    pub const fn button(hover: Rgba, radius: Pixels) -> Self {
        let mut fill = Self::new(hover, radius);
        fill.paint.button = true;
        fill
    }

    /// The color while the left button holds the element, shown at once.
    #[must_use]
    pub const fn pressed(mut self, pressed: Rgba) -> Self {
        self.paint.pressed = Some(pressed);
        self
    }

    /// The color away from the pointer.
    #[must_use]
    pub const fn base(mut self, base: Rgba) -> Self {
        self.paint.base = base;
        self
    }

    /// Whether the pointer changes the fill at all.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.paint.enabled = enabled;
        self
    }

    /// Leaves the corners on the right square.
    #[must_use]
    pub const fn square_right(mut self) -> Self {
        self.paint.corners.top_right = px(0.0);
        self.paint.corners.bottom_right = px(0.0);
        self
    }

    /// The border of the element, whose own has to be as wide and clear.
    #[must_use]
    pub const fn border(mut self, width: Pixels, color: Rgba) -> Self {
        self.paint.border = width;
        self.paint.border_color = color;
        self
    }

    /// Tells whatever holds the same link when the pointer comes and goes.
    #[must_use]
    pub fn link(mut self, link: HoverLink) -> Self {
        self.link = Some(link);
        self
    }
}

impl FillPaint {
    fn at(&self, level: f32) -> Rgba {
        if level <= 0.0 {
            self.base
        } else if level >= 1.0 {
            self.hover
        } else if self.base.a <= 0.0 {
            // A clear base has no color to pass through.
            mix(
                Rgba {
                    a: 0.0,
                    ..self.hover
                },
                self.hover,
                level,
            )
        } else {
            mix(self.base, self.hover, level)
        }
    }

    fn duration(&self, theme: &Theme, cx: &App) -> Duration {
        if !theme.animations_enabled(cx) {
            Duration::ZERO
        } else if self.button {
            theme.duration(theme.motion.fast_ms)
        } else {
            theme.duration(TAB_HOVER.highlight_ms)
        }
    }
}

/// What the element keeps between frames.
struct Held {
    fill: Entity<Fill>,
    paint: Cell<FillPaint>,
}

impl RenderOnce for HoverFill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let paint = self.paint;
        let link = self.link;
        let held = window.use_keyed_state("hover-fill", cx, |_, cx| Held {
            fill: cx.new(|_| Fill {
                paint,
                pointer: link.map_or_default(|link| link.0),
                pressed: Rc::default(),
                level: Level::default(),
            }),
            paint: Cell::new(paint),
        });
        let held = held.read(cx);
        let fill = held.fill.clone();
        if held.paint.replace(paint) != paint {
            // The fill notifies itself, so it updates after this render.
            let fill = fill.clone();
            cx.defer(move |cx| {
                fill.update(cx, |fill, cx| {
                    fill.paint = paint;
                    cx.notify();
                });
            });
        }
        fill.cached(StyleRefinement::default().absolute().inset(-paint.border))
    }
}

struct Fill {
    paint: FillPaint,
    pointer: Rc<Pointer>,
    pressed: Rc<Cell<bool>>,
    level: Level,
}

impl Render for Fill {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let paint = self.paint;
        let duration = paint.duration(cx.theme(), cx);
        let now = Instant::now();
        let over = paint.enabled && self.pointer.over();
        self.level.aim(over, now, duration);
        let level = self.level.at(now);
        if self.level.running(now) {
            window.request_animation_frame();
        }
        let color = paint
            .pressed
            .filter(|_| paint.enabled && self.pressed.get())
            .unwrap_or_else(|| paint.at(level));

        div()
            .size_full()
            .rounded_tl(paint.corners.top_left)
            .rounded_tr(paint.corners.top_right)
            .rounded_br(paint.corners.bottom_right)
            .rounded_bl(paint.corners.bottom_left)
            .border(paint.border)
            .border_color(paint.border_color)
            .bg(color)
            .child(self.track(cx))
    }
}

impl Fill {
    /// Follows the pointer over the whole element, border included.
    fn track(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity_id();
        let pointer = Rc::clone(&self.pointer);
        let pressed = self
            .paint
            .pressed
            .is_some()
            .then(|| Rc::clone(&self.pressed));
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, cx| {
                pointer.painted(&hitbox, view, window, cx);
                if let Some(pressed) = pressed {
                    follow_press(&pressed, &hitbox, view, window);
                }
                let left = Rc::clone(&pointer);
                window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        pointer.moved(&hitbox, view, window, cx);
                    }
                });
                window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        left.left_window(view, cx);
                    }
                });
            },
        )
        .absolute()
        .inset(-self.paint.border)
    }
}

/// A press holds until the button is up, wherever the pointer goes meanwhile.
fn follow_press(
    pressed: &Rc<Cell<bool>>,
    hitbox: &gpui::Hitbox,
    view: gpui::EntityId,
    window: &mut Window,
) {
    let down = Rc::clone(pressed);
    let hitbox = hitbox.clone();
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture
            && event.button == MouseButton::Left
            && hitbox.is_hovered(window)
            && !down.replace(true)
        {
            cx.notify(view);
        }
    });
    let up = Rc::clone(pressed);
    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && up.replace(false) {
            cx.notify(view);
        }
    });
    // A drag that leaves the window takes the release with it.
    let gone = Rc::clone(pressed);
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && event.pressed_button.is_none() && gone.replace(false)
        {
            cx.notify(view);
        }
    });
}
