//! A route: the address it matches, then the Space it opens in.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, ClickEvent, Context, FontWeight, MouseButton, SharedString, div};
use kr_core::{
    model::{
        library::{LibraryCommand, LibraryItem},
        menu::MenuKind,
        space::Space,
    },
    presentation::library::sections::LibraryRowKey,
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, Icon, IconView,
    color::with_opacity,
    tokens::{
        library::LIBRARY,
        library_panel::{LIBRARY_DETAIL, LIBRARY_LIST},
    },
};

use super::{colors::LibraryColors, list::ListSection, row::RowShell};
use crate::{ShellSession, workspace::popup::glyph_font_family};

/// The browser publishes a route as its address, this arrow and a Space name.
const DESTINATION: &str = " \u{2192} ";

impl ListSection {
    pub(super) fn render_route(
        &self,
        item: &LibraryItem,
        position: usize,
        count: usize,
        session: &ShellSession,
        colors: LibraryColors,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let id = item.id;
        let raw = id.get();
        let key = LibraryRowKey::Item(id);
        let active = self.row_active(key, MenuKind::LibraryItem, raw, session);
        let (address, destination) = item
            .subtitle
            .rsplit_once(DESTINATION)
            .unwrap_or((&item.subtitle, ""));
        // A name no Space has is the browser's own wording for "most recent".
        let space: Option<&Space> = session
            .store()
            .workspaces()
            .spaces()
            .iter()
            .find(|space| space.name == destination);
        let name = space.map_or_else(
            || t!("library-route-most-recent"),
            |space| SharedString::from(space.name.clone()),
        );
        let address = SharedString::from(address.to_owned());
        let shell = RowShell {
            key,
            id: ("library-route", raw),
            title: address.clone(),
            position,
            count,
            active,
            bounds: Rc::default(),
        };
        let bounds = Rc::clone(&shell.bounds);
        let ink = with_opacity(colors.text, LIBRARY_DETAIL.route_icon_opacity);
        let icon = |name: &'static str| {
            IconView::new(Icon::Standalone(name))
                .size(LIBRARY.row_icon_size)
                .color(ink)
        };
        let line = || {
            div()
                .flex()
                .items_center()
                .min_w_0()
                .gap(LIBRARY_DETAIL.route_item_gap)
        };
        let lines = div()
            .flex()
            .flex_1()
            .flex_col()
            .min_w_0()
            .gap(LIBRARY_DETAIL.route_line_gap)
            .child(
                line().child(icon("library-link")).child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::BOLD)
                        .child(address),
                ),
            )
            .child(
                line()
                    .pl(LIBRARY.row_icon_size + LIBRARY_LIST.control_gap)
                    .opacity(LIBRARY_LIST.row_subtitle_opacity)
                    .child(icon("library-route-target"))
                    .children(space.filter(|space| !space.glyph.is_empty()).map(|space| {
                        div()
                            .flex_none()
                            .w(LIBRARY.row_icon_size)
                            .text_center()
                            .text_size(theme.scale_font(LIBRARY_DETAIL.route_glyph_size))
                            .font_family(glyph_font_family(&space.glyph, theme))
                            .child(space.glyph.clone())
                    }))
                    .child(div().min_w_0().truncate().child(name)),
            );
        let remove = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.run(id, LibraryCommand::Remove, cx);
        });
        Self::row(&shell, colors, cx)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.run(id, LibraryCommand::Open, cx);
            }))
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseUpEvent, _, cx| {
                    cx.stop_propagation();
                    let full = event.modifiers.shift;
                    this.open_menu(MenuKind::LibraryItem, raw, bounds.get(), full, cx);
                }),
            )
            .child(lines)
            .when(active, |el| {
                el.child(Self::row_action(
                    ("library-route-remove", raw),
                    Icon::Standalone("library-trash"),
                    t!("library-route-remove"),
                    colors,
                    remove,
                ))
            })
            .into_any_element()
    }
}
