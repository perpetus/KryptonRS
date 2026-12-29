//! Asks before the browser deletes anything.

use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, Role, SharedString, div, px};
use kr_core::{
    model::{
        library::{LibraryCommand, LibraryConfirmation, LibrarySection},
        library_history::HistorySource,
        ui_text::library::LibraryText,
    },
    state::library::LibraryState,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, HoverFill,
    color::with_opacity,
    tokens::{
        library::LIBRARY,
        library_panel::{LIBRARY_DETAIL, LIBRARY_LIST},
    },
};

use super::{
    colors::{LibraryColors, css_shadow},
    panel::LibraryPanel,
};
use crate::{ShellSession, chrome::backdrop::core_color_to_rgba, downloads};

/// Strength of the shade over the section behind the question.
const SHADE_ALPHA: f32 = 0.25;

fn wording(
    request: LibraryConfirmation,
    library: &LibraryState,
) -> (LibraryText, LibraryText, LibraryText) {
    match request.command {
        LibraryCommand::ForgetSite => (
            LibraryText::LibraryDeleteSite,
            LibraryText::LibraryDeleteSiteHelp,
            LibraryText::LibraryDeleteAction,
        ),
        LibraryCommand::ClearDownloads => (
            LibraryText::LibraryClearDownloadsTitle,
            LibraryText::LibraryClearDownloadsHelp,
            LibraryText::LibraryClearDownloads,
        ),
        LibraryCommand::Open
        | LibraryCommand::Enable
        | LibraryCommand::Toggle
        | LibraryCommand::Remove
        | LibraryCommand::Create
        | LibraryCommand::MoreFromSite
        | LibraryCommand::EditBoost
        | LibraryCommand::CopyBoost
        | LibraryCommand::OpenBackground
        | LibraryCommand::Disable
        | LibraryCommand::ShowInFolder
        | LibraryCommand::CopyFile => {
            let archive = request.section == LibrarySection::History
                && library.history.source == HistorySource::Archive;
            let (title, help) = if archive {
                (
                    LibraryText::LibraryDeleteArchive,
                    LibraryText::LibraryDeleteArchiveHelp,
                )
            } else {
                (
                    LibraryText::LibraryDeleteEntry,
                    LibraryText::LibraryDeleteEntryHelp,
                )
            };
            (title, help, LibraryText::LibraryDeleteAction)
        }
    }
}

impl LibraryPanel {
    /// Answers the open question. Returns whether there was one.
    pub(super) fn answer(&self, accepted: bool, cx: &mut Context<Self>) -> bool {
        let serial = self
            .session()
            .upgrade()
            .and_then(|session| session.read(cx).store().library().confirmation)
            .map(|request| request.serial);
        if let Some(serial) = serial {
            self.update_session(cx, move |session, cx| {
                session.resolve_library_confirmation(serial, accepted, cx);
            });
        }
        serial.is_some()
    }

    pub(super) fn render_confirmation(
        session: &ShellSession,
        colors: LibraryColors,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let library = session.store().library();
        let request = library.confirmation?;
        let (title, help, action) = wording(request, library);
        let text = |key: LibraryText| kr_i18n::text(key.fluent_id());
        let theme = cx.theme();
        let palette = downloads::colors(session, cx);
        let radius = theme.corner(|corners| corners.button, LIBRARY_LIST.control_radius);
        let hover = colors.pill_hover;
        let button = |id: &'static str, label: SharedString, fill: Option<HoverFill>| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label.clone())
                .px(LIBRARY_LIST.chip_padding_inline)
                .py(LIBRARY_LIST.done_padding_block)
                .relative()
                .rounded(radius)
                .font_weight(FontWeight::SEMIBOLD)
                .children(fill)
                .child(label)
        };
        let card = div()
            .id("library-confirmation")
            .role(Role::AlertDialog)
            .aria_label(text(title))
            .aria_description(text(help))
            .w_full()
            .p(LIBRARY.opt_in_padding_bottom)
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
            .child(
                div()
                    .mb(LIBRARY.opt_in_title_gap)
                    .text_size(theme.scale_font(LIBRARY.opt_in_title_size))
                    .font_weight(FontWeight::BOLD)
                    .child(text(title)),
            )
            .child(
                div()
                    .text_size(theme.scale_font(LIBRARY.opt_in_body_size))
                    .line_height(gpui::relative(LIBRARY.opt_in_body_line_height))
                    .opacity(LIBRARY.opt_in_body_opacity)
                    .child(text(help)),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(LIBRARY_DETAIL.form_gap)
                    .pt(LIBRARY_DETAIL.form_buttons_top)
                    .child(
                        button(
                            "library-confirmation-cancel",
                            t!("library-route-cancel"),
                            Some(HoverFill::button(hover, radius).base(colors.pill)),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.answer(false, cx);
                        })),
                    )
                    .child(
                        button("library-confirmation-accept", text(action), None)
                            .bg(colors.accent)
                            .text_color(colors.accent_text)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.answer(true, cx);
                            })),
                    ),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .bg(with_opacity(kr_ui::color::rgb(0), SHADE_ALPHA))
                .flex()
                .items_center()
                .px(LIBRARY.opt_in_inset)
                .child(card)
                .into_any_element(),
        )
    }
}
