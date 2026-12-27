//! A Boost: its site's icon in a badge, a switch and a Delete button.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, MouseButton, ObjectFit, PathBuilder, SharedString, canvas,
    div, img, point, px,
};
use kr_core::{
    model::{
        library::{LibraryCommand, LibraryItem, LibraryItemFlag},
        menu::MenuKind,
        ui_text::library::LibraryText,
    },
    presentation::library::sections::LibraryRowKey,
};
use kr_ui::{
    ActiveTheme as _, Icon, IconView, ToggleSwitch,
    tokens::{
        library::{LIBRARY, LIBRARY_HISTORY},
        library_panel::{LIBRARY_DETAIL, LIBRARY_RAIL},
    },
};

use super::{
    colors::{LibraryColors, css_shadow},
    list::ListSection,
    row::RowShell,
};
use crate::ShellSession;

impl ListSection {
    pub(super) fn render_boost(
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
        let enabled = item.flags.has(LibraryItemFlag::Enabled);
        let key = LibraryRowKey::Item(id);
        let active = self.row_active(key, MenuKind::LibraryItem, raw, session);
        let title: SharedString = item.title.clone().into();
        let shell = RowShell {
            key,
            id: ("library-boost", raw),
            title: title.clone(),
            position,
            count,
            active,
            bounds: Rc::default(),
        };
        let bounds = Rc::clone(&shell.bounds);
        let muted = if enabled {
            1.0
        } else {
            LIBRARY_DETAIL.boost_disabled_opacity
        };
        let picture = item.image.and_then(|image| session.resolve_image(image));
        let strike = if colors.dark {
            LIBRARY_DETAIL.boost_strike_dark
        } else {
            LIBRARY_DETAIL.boost_strike_light
        };
        let badge = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(LIBRARY_DETAIL.boost_box)
            .rounded(theme.corner(|corners| corners.row, LIBRARY_DETAIL.boost_box_radius))
            .border(LIBRARY_DETAIL.boost_box_border)
            .border_color(LIBRARY_DETAIL.boost_box_fill)
            .bg(LIBRARY_DETAIL.boost_box_fill)
            .shadow(css_shadow(
                LIBRARY_RAIL.ring_shadow,
                px(0.0),
                px(0.0),
                LIBRARY_DETAIL.boost_shadow_blur,
                LIBRARY_DETAIL.boost_shadow_spread,
            ))
            .child(div().size(LIBRARY.row_icon_size).opacity(muted).map(|el| {
                match picture {
                    Some(picture) => {
                        el.child(img(picture).size_full().object_fit(ObjectFit::Contain))
                    }
                    None => el.child(
                        IconView::new(Icon::Standalone("globe"))
                            .size(LIBRARY.row_icon_size)
                            .color(colors.text),
                    ),
                }
            }))
            .when(!enabled, |el| {
                el.child(
                    canvas(
                        |bounds, _, _| {
                            // Half the strike's length along each axis of the
                            // diagonal.
                            let reach = bounds.size.width * LIBRARY_DETAIL.boost_strike_length
                                / 2.0
                                * std::f32::consts::FRAC_1_SQRT_2;
                            let center = bounds.center();
                            let mut path = PathBuilder::stroke(LIBRARY_DETAIL.boost_strike);
                            path.move_to(point(center.x - reach, center.y - reach));
                            path.line_to(point(center.x + reach, center.y + reach));
                            path.build().ok()
                        },
                        move |_, path, window, _| {
                            if let Some(path) = path {
                                window.paint_path(path, strike);
                            }
                        },
                    )
                    .absolute()
                    .inset(-LIBRARY_DETAIL.boost_box_border),
                )
            });
        let remove = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.run(id, LibraryCommand::Remove, cx);
        });
        let section = cx.weak_entity();
        let switch = ToggleSwitch::new(
            ("library-boost-switch", raw),
            kr_i18n::text(LibraryText::LibraryEnableBoost.fluent_id()),
            enabled,
        )
        .fill_on(colors.accent)
        .on_toggle(move |on, _, cx| {
            cx.stop_propagation();
            let _closed = section.update(cx, |this, cx| this.switch_boost(id, on, cx));
        });
        Self::row(&shell, colors, cx)
            .rounded(theme.corner(|corners| corners.card, LIBRARY_DETAIL.boost_radius))
            .p(LIBRARY_DETAIL.boost_padding)
            .pl(LIBRARY_DETAIL.boost_padding_start)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if enabled {
                    this.run(id, LibraryCommand::EditBoost, cx);
                } else {
                    this.switch_boost(id, true, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseUpEvent, _, cx| {
                    cx.stop_propagation();
                    let full = event.modifiers.shift;
                    this.open_menu(MenuKind::LibraryItem, raw, bounds.get(), full, cx);
                }),
            )
            .child(badge)
            .child(Self::row_text(title, item.subtitle.clone().into(), cx).opacity(muted))
            .when(active, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(LIBRARY_HISTORY.action_gap)
                        .child(Self::row_action(
                            ("library-boost-delete", raw),
                            Icon::Standalone("library-trash"),
                            kr_i18n::text(LibraryText::LibraryDeleteBoost.fluent_id()),
                            colors,
                            remove,
                        ))
                        .child(switch),
                )
            })
            .into_any_element()
    }

    fn switch_boost(
        &self,
        id: kr_core::core::ids::LibraryItemId,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        self.update_session(cx, move |session, cx| {
            if session.store().library().capabilities.boosts {
                session.set_boost_enabled(id, on, cx);
            } else {
                session.run_library_command(
                    kr_core::model::library::LibrarySection::Boosts,
                    Some(id),
                    LibraryCommand::Toggle,
                    cx,
                );
            }
        });
    }
}
