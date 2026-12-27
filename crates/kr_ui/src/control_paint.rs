//! Fills and outlines of controls, rows and menus, resolved from the theme's
//! look.

use gpui::Rgba;

use crate::{
    Theme,
    color::wash,
    look::{ControlFill, LookColors, MenuHighlight},
};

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
        self.control_paint(|colors| colors.button, surface, border)
    }

    /// The same for a text or number field.
    #[must_use]
    pub fn field_paint(&self, surface: Rgba, border: Rgba) -> ControlPaint {
        self.control_paint(|colors| colors.field, surface, border)
    }

    fn control_paint(
        &self,
        of: impl FnOnce(&LookColors) -> ControlFill,
        surface: Rgba,
        border: Rgba,
    ) -> ControlPaint {
        self.look_colors().map_or(
            ControlPaint {
                rest: surface,
                hover: self.palette.button_hover,
                border,
                pressed: None,
                hover_border: None,
            },
            |colors| {
                let fill = of(colors);
                ControlPaint {
                    rest: fill.rest,
                    hover: fill.hover,
                    border: fill.border,
                    pressed: Some(fill.pressed),
                    hover_border: fill.accent_on_hover.then_some(self.accent),
                }
            },
        )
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
