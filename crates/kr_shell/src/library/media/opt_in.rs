//! The card that asks before the section looks for files, and the placeholders
//! behind it.

use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, Role, bounds, canvas, div, point, px, size};
use kr_core::model::{
    library::{LibraryCommand, LibrarySection},
    ui_text::library::LibraryText,
};
use kr_ui::{
    ActiveTheme as _, Icon, IconView, SpriteIcon,
    color::with_opacity,
    tokens::{
        library::LIBRARY,
        library_panel::{LIBRARY_DETAIL, LIBRARY_LIST},
    },
};

use super::{MediaSection, text};
use crate::{
    ShellSession,
    chrome::backdrop::core_color_to_rgba,
    downloads,
    library::colors::{LibraryColors, css_shadow},
};

impl MediaSection {
    /// Rounded placeholders filling the section behind the card.
    fn render_skeleton(colors: LibraryColors) -> gpui::Div {
        let fill = colors.pill;
        let shapes = canvas(
            move |area, _, _| {
                let width = f32::from(area.size.width);
                let height = f32::from(area.size.height);
                let side = f32::from(LIBRARY.skeleton_tile);
                // A whole number of tiles fills the width, as wide as needed.
                let columns = (width / side).round().max(1.0);
                let cell = width / columns;
                (cell, columns, (height / cell).ceil())
            },
            move |area, (cell, columns, rows), window, _| {
                let inset = cell * LIBRARY_DETAIL.skeleton_inset;
                let radius = px(cell * LIBRARY_DETAIL.skeleton_radius);
                let tile = size(px(cell - inset * 2.0), px(cell - inset * 2.0));
                let mut y = 0.0;
                while y < rows {
                    let mut x = 0.0;
                    while x < columns {
                        let origin = point(
                            area.origin.x + px(x * cell + inset),
                            area.origin.y + px(y * cell + inset),
                        );
                        window.paint_quad(
                            gpui::fill(bounds(origin, tile), fill).corner_radii(radius),
                        );
                        x += 1.0;
                    }
                    y += 1.0;
                }
            },
        )
        .size_full();
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .opacity(LIBRARY.skeleton_opacity)
            .child(shapes)
    }

    /// Asks before the section reads any folder.
    pub(super) fn render_opt_in(
        &self,
        session: &ShellSession,
        colors: LibraryColors,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let palette = downloads::colors(session, cx);
        let button_label = text(LibraryText::LibraryMediaOptInButton);
        let card = div()
            .id("library-media-opt-in")
            .role(Role::Group)
            .aria_label(text(LibraryText::LibraryMediaOptInTitle))
            .w_full()
            .pt(LIBRARY.opt_in_padding_top)
            .px(LIBRARY.opt_in_padding_inline)
            .pb(LIBRARY.opt_in_padding_bottom)
            .rounded(theme.corner(|corners| corners.dialog, LIBRARY.opt_in_radius))
            .bg(core_color_to_rgba(palette.opt_in))
            .border_1()
            .border_color(core_color_to_rgba(palette.opt_in_border))
            .shadow(theme.surface_shadows(css_shadow(
                with_opacity(kr_ui::color::rgb(0), LIBRARY.opt_in_shadow_alpha),
                px(0.0),
                LIBRARY.opt_in_shadow_offset,
                LIBRARY.opt_in_shadow_blur,
                px(0.0),
            )))
            .flex()
            .flex_col()
            .items_center()
            .text_center()
            .child(
                div()
                    .size(LIBRARY.opt_in_icon_size)
                    .mb(LIBRARY.opt_in_icon_gap)
                    .child(SpriteIcon::placed(
                        self.sprite.clone(),
                        LIBRARY.opt_in_icon_size,
                    )),
            )
            .child(
                div()
                    .mb(LIBRARY.opt_in_title_gap)
                    .text_size(theme.scale_font(LIBRARY.opt_in_title_size))
                    .font_weight(FontWeight::BOLD)
                    .child(text(LibraryText::LibraryMediaOptInTitle)),
            )
            .child(
                div()
                    .mb(LIBRARY.opt_in_body_gap)
                    .text_size(theme.scale_font(LIBRARY.opt_in_body_size))
                    .line_height(gpui::relative(LIBRARY.opt_in_body_line_height))
                    .opacity(LIBRARY.opt_in_body_opacity)
                    .child(text(LibraryText::LibraryMediaOptInBody)),
            )
            .child(
                div()
                    .id("library-media-enable")
                    .role(Role::Button)
                    .aria_label(button_label.clone())
                    .w_full()
                    .px(LIBRARY.accent_padding_inline)
                    .py(LIBRARY.accent_padding_block)
                    .rounded(theme.corner(|corners| corners.button, LIBRARY.accent_radius))
                    .bg(colors.accent)
                    .text_color(colors.accent_text)
                    .font_weight(FontWeight::SEMIBOLD)
                    .hover(|style| style.opacity(LIBRARY_LIST.button_icon_opacity))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_session(cx, |session, cx| {
                            session.run_library_command(
                                LibrarySection::Media,
                                None,
                                LibraryCommand::Enable,
                                cx,
                            );
                        });
                    }))
                    .child(button_label),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_start()
                    .justify_center()
                    .gap(LIBRARY.opt_in_note_gap)
                    .mt(LIBRARY.opt_in_note_margin)
                    .text_size(theme.scale_font(LIBRARY.opt_in_note_size))
                    .opacity(LIBRARY.opt_in_note_opacity)
                    .child(
                        div().flex_none().mt(px(2.0)).child(
                            IconView::new(Icon::Standalone("library-lock"))
                                .size(LIBRARY.opt_in_note_icon)
                                .color(colors.text),
                        ),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .text_left()
                            .child(text(LibraryText::LibraryMediaOptInNote)),
                    ),
            );
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(self.pulse.wrap_placeholders(Self::render_skeleton(colors)))
            .child(
                self.pulse.wrap_card(
                    div()
                        .absolute()
                        .inset_0()
                        .px(LIBRARY.opt_in_inset)
                        .flex()
                        .items_center()
                        .child(card),
                ),
            )
            .into_any_element()
    }
}
