//! Fills and outlines of controls, rows and menus, resolved from the theme's
//! look.

use gpui::{BoxShadow, Pixels, Rgba, StatefulInteractiveElement, StyleRefinement, Styled, px};

use crate::{
    Theme,
    color::{accent_ink, rgb, wash},
    look::{ControlFill, LookColors, MenuHighlight, RimLight},
};

/// From this opacity on a fill counts as the background of its text.
const SOLID: f32 = 0.9;

/// The glow under the bright line on a glass edge.
const RIM_GLOW_DEPTH: Pixels = px(2.0);
const RIM_GLOW_BLUR: Pixels = px(1.5);

/// A control's fill and outline by state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlPaint {
    pub rest: Rgba,
    pub hover: Rgba,
    pub border: Rgba,
    /// States that Krypton's look leaves as they are.
    pub pressed: Option<Rgba>,
    pub hover_border: Option<Rgba>,
}

impl ControlPaint {
    /// Krypton's paint, which changes only its fill under the pointer.
    #[must_use]
    pub const fn krypton(rest: Rgba, hover: Rgba, border: Rgba) -> Self {
        Self {
            rest,
            hover,
            border,
            pressed: None,
            hover_border: None,
        }
    }

    /// The control's style under the pointer.
    #[must_use]
    pub fn hovered(self, style: StyleRefinement) -> StyleRefinement {
        let style = style.bg(self.hover);
        match self.hover_border {
            Some(border) => style.border_color(border),
            None => style,
        }
    }
}

/// An element drawn in a [`ControlPaint`].
pub trait PaintedControl: StatefulInteractiveElement + Styled {
    /// Fills and outlines the element in every state. The outline's width is
    /// the caller's.
    #[must_use]
    fn painted(self, paint: ControlPaint) -> Self {
        let control = self
            .bg(paint.rest)
            .border_color(paint.border)
            .hover(move |style| paint.hovered(style));
        match paint.pressed {
            Some(pressed) => control.active(move |style| style.bg(pressed)),
            None => control,
        }
    }
}

impl<E: StatefulInteractiveElement + Styled> PaintedControl for E {}

/// How a menu or list marks the row under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HighlightPaint {
    pub hover: Rgba,
    pub pressed: Rgba,
    pub outline: Option<Rgba>,
    /// The text and icon colour on the highlight, where it isn't the row's own.
    pub ink: Option<Rgba>,
}

impl Theme {
    /// A button's paint: the look's own, or `surface` inside `border` with the
    /// chrome's hover fill in Krypton's.
    #[must_use]
    pub fn button_paint(&self, surface: Rgba, border: Rgba) -> ControlPaint {
        self.button_paint_or(ControlPaint::krypton(
            surface,
            self.palette.button_hover,
            border,
        ))
    }

    /// A button's paint: the look's own, or `krypton` in Krypton's.
    #[must_use]
    pub fn button_paint_or(&self, krypton: ControlPaint) -> ControlPaint {
        self.control_paint(|colors| colors.button, krypton)
    }

    /// The same as [`Self::button_paint`] for a text or number field.
    #[must_use]
    pub fn field_paint(&self, surface: Rgba, border: Rgba) -> ControlPaint {
        self.control_paint(
            |colors| colors.field,
            ControlPaint::krypton(surface, self.palette.button_hover, border),
        )
    }

    fn control_paint(
        &self,
        of: impl FnOnce(&LookColors) -> ControlFill,
        krypton: ControlPaint,
    ) -> ControlPaint {
        self.look_colors().map_or(krypton, |colors| {
            let fill = of(colors);
            ControlPaint {
                rest: fill.rest,
                hover: fill.hover,
                border: fill.border,
                pressed: Some(fill.pressed),
                hover_border: fill.accent_on_hover.then_some(self.accent),
            }
        })
    }

    /// The fill and ink of a button in the accent colour: the accent itself in
    /// a look of its own, or `fill` in Krypton's. The ink is light on a dark
    /// fill and dark on a light one. `ink` is for the system's own contrast
    /// colours, and for a fill that lets its background through.
    #[must_use]
    pub fn accent_fill(&self, fill: Rgba, ink: Rgba) -> (Rgba, Rgba) {
        if self.look_colors().is_some() {
            (self.accent, self.accent_ink())
        } else if self.system.high_contrast || fill.a < SOLID {
            (fill, ink)
        } else {
            (fill, accent_ink(fill))
        }
    }

    /// The colour behind selected text.
    #[must_use]
    pub fn text_selection(&self) -> Rgba {
        self.look_colors().map_or(self.palette.selection, |colors| {
            wash(self.accent, colors.text_selection)
        })
    }

    /// The shadows of a popup or dialog: its own `shadows` and, in a look that
    /// draws glass, the light on its upper and lower edges.
    #[must_use]
    pub fn surface_shadows(&self, mut shadows: Vec<BoxShadow>) -> Vec<BoxShadow> {
        let rim = self.look_colors().and_then(|colors| colors.rim);
        if let Some(rim) = rim.or_else(|| self.popup_glass_rim()) {
            light_edges(rim, &mut shadows);
        }
        shadows
    }

    /// How menus mark the row under the pointer.
    #[must_use]
    pub fn menu_highlight(&self) -> HighlightPaint {
        let krypton = HighlightPaint {
            hover: self.palette.button_hover,
            pressed: self.palette.button_pressed,
            outline: None,
            ink: None,
        };
        let Some(style) = self.look.style().filter(|_| !self.system.high_contrast) else {
            return krypton;
        };
        match style.menu_highlight {
            MenuHighlight::Wash { hover, pressed } => HighlightPaint {
                hover: wash(self.palette.text, hover),
                pressed: wash(self.palette.text, pressed),
                ..krypton
            },
            MenuHighlight::Accent => HighlightPaint {
                hover: self.accent,
                pressed: self.accent,
                outline: None,
                ink: Some(self.accent_ink()),
            },
            MenuHighlight::Outlined { fill } => HighlightPaint {
                hover: wash(self.accent, fill),
                pressed: wash(self.accent, fill),
                outline: Some(self.accent),
                ink: None,
            },
        }
    }

    /// The fill and outline of a selected row in a list.
    #[must_use]
    pub fn row_selection(&self) -> (Rgba, Option<Rgba>) {
        let highlight = self.menu_highlight();
        if highlight.outline.is_some() {
            (highlight.hover, highlight.outline)
        } else {
            (self.palette.tab_active, None)
        }
    }
}

/// Lights the upper and lower edges of a surface from inside.
pub(crate) fn light_edges(rim: RimLight, shadows: &mut Vec<BoxShadow>) {
    let light = |offset: Pixels, blur: Pixels, opacity: f32| {
        BoxShadow::new(px(0.0), offset, wash(rgb(0xFF_FFFF), opacity).into())
            .blur_radius(blur)
            .inset()
    };
    shadows.extend([
        light(rim.depth, px(0.0), rim.line),
        light(-rim.depth, px(0.0), rim.line),
        light(RIM_GLOW_DEPTH, RIM_GLOW_BLUR, rim.glow),
        light(-RIM_GLOW_DEPTH, RIM_GLOW_BLUR, rim.glow),
    ]);
}
