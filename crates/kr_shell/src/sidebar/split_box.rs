//! The boxes that show where each tab of a split row starts and ends.
use gpui::prelude::*;
use gpui::{Div, Pixels, Rgba, div, px};
use kr_ui::{Appearance, Theme, tokens::tabs::SPLIT_VIEW};

use super::tab_drag::indicator_color;

/// One tab's box inside its half of the row.
#[derive(Clone, Copy)]
pub(crate) struct SplitBox {
    fill: Rgba,
    border: Rgba,
}

impl SplitBox {
    /// A tab of a split, in a row that is `selected` or not.
    pub(crate) fn tab(selected: bool, theme: &Theme) -> Self {
        if theme.system.high_contrast {
            return Self::outline(theme.palette.text);
        }
        Self {
            fill: if selected {
                theme.palette.favorite
            } else {
                theme.palette.tab_hover
            },
            border: match theme.appearance {
                Appearance::Dark => SPLIT_VIEW.member_border_dark,
                Appearance::Light => SPLIT_VIEW.member_border_light,
            },
        }
    }

    /// Where a dragged tab would go.
    pub(crate) fn placeholder(theme: &Theme) -> Self {
        let border = indicator_color(theme);
        if theme.system.high_contrast {
            return Self::outline(border);
        }
        Self {
            fill: Rgba {
                a: SPLIT_VIEW.placeholder_fill,
                ..theme.accent
            },
            border,
        }
    }

    fn outline(border: Rgba) -> Self {
        Self {
            fill: Rgba::default(),
            border,
        }
    }

    /// Fills the tab's part of the row behind what the tab shows.
    pub(crate) fn element(self, theme: &Theme) -> Div {
        let side = SPLIT_VIEW.member_gap / 2.0;
        let inset = SPLIT_VIEW.row_padding + side;
        div()
            .absolute()
            .top(inset)
            .bottom(inset)
            .left(side)
            .right(side)
            .rounded(Self::radius(inset, theme))
            .border(SPLIT_VIEW.member_border_width)
            .border_color(self.border)
            .bg(self.fill)
    }

    /// Follows the row's own corner.
    fn radius(inset: Pixels, theme: &Theme) -> Pixels {
        let row = theme.resolve_radius(theme.radii.tab);
        (row - inset).max(row.min(px(2.0)))
    }
}
