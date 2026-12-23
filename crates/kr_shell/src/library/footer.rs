//! Close and tab-choosing buttons below the rail.

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, ElementId, SharedString, Window, div};
use kr_i18n::t;
use kr_ui::{Icon, IconButton, IconRole, tokens::library::LIBRARY};

use super::{colors::LibraryColors, panel::LibraryPanel};
use crate::chrome::tooltip::{tooltip_dismiss, tooltip_hover, tooltip_leave};

impl LibraryPanel {
    pub(super) fn render_footer(
        &self,
        on_right: bool,
        colors: LibraryColors,
        cx: &Context<Self>,
    ) -> AnyElement {
        let close = cx.listener(|this, _, _, cx| {
            tooltip_dismiss(cx);
            this.close(cx);
        });
        let customize = cx.listener(|this, _, _, cx| {
            tooltip_dismiss(cx);
            this.toggle_customizing(cx);
        });
        // The arrow points to the edge the panel leaves by.
        let arrow = if on_right {
            IconRole::Forward
        } else {
            IconRole::Back
        };
        div()
            .flex()
            .flex_none()
            .when(on_right, Styled::flex_row_reverse)
            .justify_between()
            .p(LIBRARY.footer_padding)
            .child(
                self.with_tooltip(
                    "library-close",
                    t!("library-close"),
                    IconButton::new("library-close-button", arrow, t!("library-close"))
                        .color(colors.text)
                        .on_click(close),
                ),
            )
            .child(
                self.with_tooltip(
                    "library-customize",
                    t!("library-customize"),
                    IconButton::new(
                        "library-customize-button",
                        Icon::Standalone("library-paintbrush"),
                        t!("library-customize"),
                    )
                    .color(colors.text)
                    .active(self.customizing())
                    .on_click(customize),
                ),
            )
            .into_any_element()
    }

    /// Shows the chrome's own tooltip, which the panel's window can't clip.
    pub(super) fn with_tooltip(
        &self,
        id: impl Into<ElementId>,
        text: SharedString,
        child: impl IntoElement,
    ) -> AnyElement {
        let id = id.into();
        let owner = id.clone();
        let session = self.session().clone();
        div()
            .id(id)
            .on_hover(move |hovered: &bool, window: &mut Window, cx: &mut App| {
                let host = session
                    .upgrade()
                    .map(|session| std::rc::Rc::clone(session.read(cx).host()));
                match host {
                    Some(host) if *hovered => {
                        tooltip_hover(owner.clone(), text.clone(), host, window, cx);
                    }
                    _ => tooltip_leave(&owner, cx),
                }
            })
            .child(child)
            .into_any_element()
    }
}
