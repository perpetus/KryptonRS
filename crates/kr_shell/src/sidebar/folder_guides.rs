//! The thin lines that lead from an open folder's icon to its rows.

use gpui::{Div, Pixels, Styled as _, div, px};
use kr_core::presentation::folder_guides::FolderGuides;
use kr_ui::{Theme, tokens::tabs::FOLDER};

/// The lines that cross one row's slot. They only paint, so a press goes to the
/// row under them. `turns` is off where the row has no icon to turn to.
pub(super) fn folder_guide_lines(
    guides: FolderGuides,
    row_height: Pixels,
    turns: bool,
    theme: &Theme,
) -> impl Iterator<Item = Div> + use<> {
    let width = theme.spacing.separator_thickness;
    let color = theme.palette.separator;
    guides.lines().map(move |guide| {
        let line = div()
            .absolute()
            .top_0()
            .left(px(guide.inset) + FOLDER.guide_x)
            .border_l(width)
            .border_color(color);
        if !guide.ends {
            return line.h_full();
        }
        let line = line.h(row_height / 2.0);
        if turns {
            line.w(FOLDER.guide_turn)
                .border_b(width)
                .rounded_bl(FOLDER.guide_turn)
        } else {
            line
        }
    })
}
