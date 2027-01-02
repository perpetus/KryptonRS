//! Placement helpers for plugin mount points and Krypton's recovery control.

use gpui::{AnyElement, App, IntoElement, Role, WeakEntity, div, prelude::*, px};
use kr_core::{
    model::menu::MenuKind, plugin::slots::SlotId, presentation::start_page::start_page_layout,
};
use kr_i18n::t;
use kr_ui::{ActiveTheme as _, FocusStop};

use super::slots::SlotSide;
use crate::ShellSession;

pub(crate) const fn menu_slot(kind: MenuKind) -> Option<SlotId> {
    match kind {
        MenuKind::App => Some(SlotId::MenuApp),
        MenuKind::Tab => Some(SlotId::MenuTab),
        MenuKind::Space => Some(SlotId::MenuSpace),
        MenuKind::BackHistory
        | MenuKind::ForwardHistory
        | MenuKind::Reload
        | MenuKind::Action
        | MenuKind::Sidebar
        | MenuKind::Settings
        | MenuKind::Theme
        | MenuKind::Create
        | MenuKind::Page
        | MenuKind::Workspaces
        | MenuKind::Library
        | MenuKind::SiteData
        | MenuKind::SidebarLayout
        | MenuKind::Security
        | MenuKind::Download
        | MenuKind::LibraryItem
        | MenuKind::QuickWindowSpaces
        | MenuKind::QuickWindowProfiles
        | MenuKind::NewTabContainers
        | MenuKind::NewTab
        | MenuKind::Inbox => None,
    }
}

pub(crate) fn start_page(session: &ShellSession, cx: &App) -> Option<AnyElement> {
    let card = session.layout().card;
    if !session.store().draws_start_page() || card.is_empty() {
        return None;
    }
    let before = session.plugin_slot(SlotId::StartPageBelowBar, SlotSide::Before, cx);
    let after = session.plugin_slot(SlotId::StartPageBelowBar, SlotSide::After, cx);
    if before.is_none() && after.is_none() {
        return None;
    }
    let bar = start_page_layout(card).bar;
    if bar.is_empty() {
        return None;
    }
    Some(
        div()
            .absolute()
            .top(px(bar.bottom() - card.y))
            .left(px(bar.x - card.x))
            .w(px(bar.width))
            .flex()
            .flex_col()
            .children(before)
            .children(after)
            .into_any_element(),
    )
}

pub(crate) fn recovery(
    session: &ShellSession,
    owner: &WeakEntity<ShellSession>,
    cx: &App,
) -> Option<AnyElement> {
    if !session.recovery_notice() {
        return None;
    }
    let owner = owner.clone();
    let theme = cx.theme();
    let radius = theme.resolve_radius(theme.radii.button);
    Some(
        FocusStop::new(
            div()
                .id("plugin-recovery-settings")
                .role(Role::Button)
                .aria_label(t!("plugins-open-settings"))
                .rounded(radius)
                .px(theme.spacing.field_padding)
                .text_color(theme.palette.text)
                .bg(theme.palette.overlay)
                .child(t!("plugins-open-settings"))
                .on_click(move |_, _, cx| {
                    drop(owner.update(cx, ShellSession::open_plugin_settings));
                }),
            radius,
        )
        .into_any_element(),
    )
}
