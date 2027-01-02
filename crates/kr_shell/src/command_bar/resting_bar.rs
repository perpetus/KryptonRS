//! The search bar of the new tab page while it is closed. The open one has its
//! own window, which takes this one's place without anything moving.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, Entity, FontWeight, Role, div, px};
use kr_core::{
    core::geometry::Rect,
    presentation::{actions::present_dictation_action, address::present_command_bar},
};
use kr_ui::{
    ActiveTheme as _, Icon, IconRole, IconSurface, IconView, search_font_size,
    tokens::{engine_menu::ENGINE_MENU, search::OVERLAY},
};

use super::{
    ask_hint::ask_hint, chat_frame::input_margin, engine_icon::EngineIcon, microphone::Microphone,
};
use crate::ShellSession;

/// Draws the bar at `bounds`. While the open bar covers it only its card stays,
/// so that nothing shows through.
pub(crate) fn resting_bar(session: &Entity<ShellSession>, bounds: Rect, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let guard = session.read(cx);
    let bar = present_command_bar(guard.store(), &guard.layout());
    let (fill, border) = if bar.menu_backdrop {
        (theme.menu.background, theme.menu.border)
    } else {
        (theme.search.background, theme.search.border)
    };
    let label = kr_i18n::t!("address-address");
    let opens = session.clone();
    div()
        .id("start-page-bar")
        .role(Role::Button)
        .aria_label(label.clone())
        .aria_expanded(bar.open)
        .absolute()
        .left(px(bounds.x))
        .top(px(bounds.y))
        .w(px(bounds.width))
        .h(px(bounds.height))
        .rounded(theme.resolve_radius(theme.radii.overlay))
        .bg(fill)
        .border(OVERLAY.border_width)
        .border_color(border)
        .cursor_text()
        .on_click(move |_, _, cx| {
            opens.update(cx, |session, cx| session.focus_address(true, cx));
        })
        .when(!bar.open, |card| {
            card.child(
                div()
                    .size_full()
                    .px(input_margin(false, theme))
                    .flex()
                    .items_center()
                    .child(leading_icon(guard, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(search_font_size(theme, false))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.search.description)
                            .child(label),
                    )
                    .children(ask_button(session, bounds, cx))
                    .children(microphone(session, cx)),
            )
        })
        .into_any_element()
}

/// The search engine's icon where the open bar has the button that changes it.
fn leading_icon(session: &ShellSession, cx: &App) -> Div {
    let theme = cx.theme();
    let size = theme.spacing.icon_size;
    let glyph = |role: IconRole| {
        IconView::new(Icon::Role(role))
            .color(theme.search.text)
            .surface(IconSurface::Menu)
    };
    let slot = div().relative().flex_none().size(size).mr(OVERLAY.icon_gap);
    let Some(engines) = session.store().default_engine() else {
        return slot.child(glyph(IconRole::Search).size(size));
    };
    slot.child(EngineIcon::of(engines.current, session).render(size, cx))
        .when(engines.can_change, |slot| {
            slot.child(
                div()
                    .absolute()
                    .left(size + ENGINE_MENU.chevron_gap)
                    .top_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .opacity(ENGINE_MENU.chevron_opacity)
                    .child(glyph(IconRole::ChevronDown).size(ENGINE_MENU.chevron_size)),
            )
        })
}

fn ask_button(session: &Entity<ShellSession>, bounds: Rect, cx: &App) -> Option<AnyElement> {
    if !session.read(cx).store().chat_available() {
        return None;
    }
    let session = session.clone();
    ask_hint(
        px(bounds.width),
        OVERLAY.input_height,
        move |_, _, cx| {
            session.update(cx, |session, cx| {
                session.focus_address(true, cx);
                session.open_chat(cx);
            });
            cx.stop_propagation();
        },
        cx,
    )
}

fn microphone(session: &Entity<ShellSession>, cx: &App) -> Option<AnyElement> {
    let guard = session.read(cx);
    let microphone = Microphone::new(&present_dictation_action(guard.store().actions())?);
    let session = session.clone();
    let button = microphone.render(
        Rc::clone(guard.host()),
        move |_, _, cx| {
            session.update(cx, |session, cx| {
                session.focus_address(true, cx);
                session.toggle_dictation(cx);
            });
            cx.stop_propagation();
        },
        cx,
    );
    Some(button.into_any_element())
}
