//! The chat's button. It opens the chat beside the page and closes it again, so
//! a chat never needs a key or a menu. Every layout has one: in the toolbar
//! before the app menu, in a sidebar with the header after its toggle, and at
//! the end of the address field where that header is too narrow.

use gpui::prelude::*;
use gpui::{AnyElement, WeakEntity, div};
use kr_i18n::t;
use kr_ui::{Icon, IconButton, IconRole, Theme};

use super::ToolbarColors;
use crate::{
    ShellSession,
    chrome::tooltip::{hover_tooltip, tooltip_dismiss},
};

const ID: &str = "header-chat";

/// Buttons in the row of a sidebar's header, this one included.
const SIDEBAR_BUTTONS: f32 = 6.0;

/// What the button takes of a row.
pub(super) fn extent(theme: &Theme) -> f32 {
    f32::from(theme.spacing.button_size + 2.0 * theme.spacing.button_margin)
}

/// Whether a sidebar's header has room for the button in a row `width` wide.
pub(super) fn fits_sidebar(width: f32, theme: &Theme) -> bool {
    width >= SIDEBAR_BUTTONS * extent(theme)
}

/// The button, where this window has a chat that isn't the page itself. `probe`
/// keeps its place out of the area that moves the window.
pub(super) fn chat_button(
    shell: &ShellSession,
    session: &WeakEntity<ShellSession>,
    colors: ToolbarColors,
    theme: &Theme,
    probe: Option<AnyElement>,
) -> Option<AnyElement> {
    let open = shell.chat_toggle()?;
    let label = if open {
        t!("assistant-hide-chat")
    } else {
        t!("assistant-ask-ai")
    };
    let click_session = session.clone();
    let button = IconButton::new(ID, Icon::Role(IconRole::Sparkles), label.clone())
        .tab_stop()
        .size(theme.spacing.button_size)
        .icon_size(theme.spacing.icon_size)
        .color(colors.icon)
        .surface(colors.surface)
        .active(open)
        .on_click(move |_, _, cx| {
            // A field under the button would open the search.
            cx.stop_propagation();
            let session = click_session.clone();
            cx.defer(move |cx| {
                if let Some(session) = session.upgrade() {
                    session.update(cx, ShellSession::toggle_chat);
                }
            });
        });
    Some(
        div()
            .id("header-chat-tooltip")
            .relative()
            .flex_none()
            .mx(theme.spacing.button_margin)
            .on_hover(hover_tooltip(session, ID, label))
            .on_any_mouse_down(|_, _, cx| tooltip_dismiss(cx))
            .children(probe)
            .child(button)
            .into_any_element(),
    )
}
