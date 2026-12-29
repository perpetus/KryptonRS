//! The column of section tabs, and choosing which of them to show.

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt as _, AnyElement, Context, FontWeight, MouseButton, MouseUpEvent, Role,
    Window, bounds, div, px, relative, size,
};
use kr_core::{
    model::{
        library::{LibrarySection, LibrarySectionFlag},
        menu::MenuKind,
    },
    presentation::library::{
        downloads::present_download_stack,
        sections::{library_section_text, library_sections},
    },
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, Icon, IconView, ProgressRing, SpriteIcon,
    color::with_opacity,
    tokens::{
        library::LIBRARY,
        library_panel::{LIBRARY_RAIL, PANEL_EASE},
    },
};

use super::{
    colors::{LibraryColors, css_shadow},
    panel::LibraryPanel,
};

/// Values shared by every tab in one render of the rail.
#[derive(Clone, Copy)]
struct RailLook {
    colors: LibraryColors,
    margins: bool,
    labels: bool,
    count: usize,
    download: Option<f32>,
    /// The Media section reads the user's folders, and can be turned off.
    media_on: bool,
}

impl LibraryPanel {
    pub(super) fn render_rail(
        &self,
        client_height: gpui::Pixels,
        colors: LibraryColors,
        cx: &Context<Self>,
    ) -> AnyElement {
        let Some(session) = self.session().upgrade() else {
            return div().into_any_element();
        };
        let library = session.read(cx).store().library();
        let active = library.section;
        let customizing = self.customizing();
        let sections: Vec<(LibrarySection, bool)> = library_sections(library)
            .map(|section| (section, library.rail_hidden(section)))
            .filter(|&(_, hidden)| customizing || !hidden)
            .collect();
        let stack = present_download_stack(library);
        let look = RailLook {
            colors,
            margins: client_height > LIBRARY_RAIL.compact_height,
            labels: client_height > LIBRARY.labels_min_height,
            count: sections.len(),
            download: stack.downloading.then_some(stack.progress),
            media_on: library
                .section_flags(LibrarySection::Media)
                .has(LibrarySectionFlag::Enabled),
        };
        div()
            .id("library-rail")
            .role(Role::TabList)
            .aria_label(t!("library-sections"))
            .flex()
            .flex_col()
            .gap(LIBRARY_RAIL.tab_rail_gap)
            .justify_between()
            .min_h_0()
            .overflow_y_scroll()
            .children(
                sections
                    .into_iter()
                    .enumerate()
                    .map(|(position, (section, hidden))| {
                        self.render_tab(position, section, section == active, hidden, look, cx)
                    }),
            )
            .into_any_element()
    }

    fn render_tab(
        &self,
        position: usize,
        section: LibrarySection,
        active: bool,
        hidden: bool,
        look: RailLook,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let customizing = self.customizing();
        let radius = theme.corner(|corners| corners.row, LIBRARY.tab_radius);
        let label = kr_i18n::text(library_section_text(section).fluent_id());
        let colors = look.colors;
        let group = label.clone();
        let pressed = !customizing && self.pressed() == Some(section);
        let inset = (1.0 - LIBRARY.tab_pressed_scale) / 2.0;
        let fill = div()
            .absolute()
            .rounded(radius)
            .when(active, |el| {
                el.bg(colors.tab_active)
                    .when_some(colors.tab_outline, |el, outline| {
                        el.border_1().border_color(outline)
                    })
            })
            .when(!active, |el| {
                el.group_hover(group.clone(), move |style| style.bg(colors.tab_hover))
            });
        let fill = if theme.animations_enabled(cx) && self.was_pressed(section) {
            fill.with_animation(
                ("library-tab-press", usize::from(pressed)),
                Animation::new(theme.duration(LIBRARY_RAIL.tab_press_ms))
                    .with_easing(PANEL_EASE.easing()),
                move |fill, progress| {
                    let amount = if pressed { progress } else { 1.0 - progress };
                    fill.inset(relative(inset * amount))
                },
            )
            .into_any_element()
        } else {
            fill.inset(relative(if pressed { inset } else { 0.0 }))
                .into_any_element()
        };
        let ring = look
            .download
            .filter(|_| section == LibrarySection::Downloads)
            .map(|progress| {
                div()
                    .absolute()
                    .top(LIBRARY.tab_padding_block)
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .size(LIBRARY.tab_icon_size)
                            .rounded_full()
                            .bg(colors.badge)
                            .shadow(css_shadow(
                                LIBRARY_RAIL.ring_shadow,
                                px(0.0),
                                px(0.0),
                                LIBRARY_RAIL.ring_shadow_blur,
                                LIBRARY_RAIL.ring_shadow_spread,
                            ))
                            .child(ProgressRing {
                                size: LIBRARY.tab_icon_size,
                                stroke: LIBRARY_RAIL.ring_width,
                                track: colors.text,
                                fill: colors.accent,
                                progress,
                                turn: 0.0,
                            }),
                    )
            });

        div()
            .id(("library-tab", section.index()))
            .role(Role::Tab)
            .aria_label(label.clone())
            .aria_selected(active)
            .aria_position_in_set(position + 1)
            .aria_size_of_set(look.count)
            .group(group)
            .relative()
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(LIBRARY.tab_gap)
            .mx(LIBRARY.tab_margin)
            .when(look.margins, |el| el.my(LIBRARY.tab_margin))
            .py(LIBRARY.tab_padding_block)
            .rounded(radius)
            .font_weight(FontWeight::SEMIBOLD)
            .when(customizing, |el| {
                el.border_1()
                    .border_dashed()
                    .border_color(with_opacity(colors.text, LIBRARY_RAIL.outline_alpha))
            })
            .when(!customizing, |el| {
                el.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| this.press_tab(Some(section), cx)),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.press_tab(None, cx)),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| this.press_tab(None, cx)),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.select_section(section, window, cx);
                }))
                .when(look.media_on && section == LibrarySection::Media, |el| {
                    el.on_mouse_up(MouseButton::Right, cx.listener(Self::open_media_menu))
                })
            })
            .child(fill)
            .children(ring)
            .child(
                div()
                    .size(LIBRARY.tab_icon_size)
                    .overflow_hidden()
                    .child(SpriteIcon::placed(
                        self.sprite(section).clone(),
                        LIBRARY.tab_icon_size,
                    )),
            )
            .when(look.labels, |el| el.child(label))
            .when(customizing && hidden, |el| {
                el.opacity(LIBRARY_RAIL.hidden_opacity)
            })
            .when(customizing, |el| {
                el.child(Self::render_tab_toggle(section, hidden, colors, cx))
            })
            .into_any_element()
    }

    /// Offers to turn the Media section off. The browser fills the menu.
    fn open_media_menu(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let at = bounds(event.position, size(px(0.0), px(0.0)));
        let full = event.modifiers.shift;
        self.update_session(cx, move |session, cx| {
            let anchor = session.library_bounds_to_frame(at);
            let _request = session.request_menu(MenuKind::LibraryItem, 0, anchor, full, cx);
        });
    }

    /// The round button that takes a tab out of the rail or puts it back.
    fn render_tab_toggle(
        section: LibrarySection,
        hidden: bool,
        colors: LibraryColors,
        cx: &Context<Self>,
    ) -> AnyElement {
        let (label, icon) = if hidden {
            (t!("library-tab-restore"), Icon::Standalone("library-plus"))
        } else {
            (t!("library-tab-remove"), Icon::Standalone("close"))
        };
        let hover = colors.toggle_hover;
        div()
            .id(("library-tab-toggle", section.index()))
            .role(Role::Button)
            .aria_label(label)
            .absolute()
            .top(LIBRARY_RAIL.toggle_offset)
            .left(LIBRARY_RAIL.toggle_offset)
            .size(LIBRARY_RAIL.toggle_size)
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(colors.outline)
            .bg(colors.toggle)
            .shadow(css_shadow(
                LIBRARY_RAIL.toggle_shadow,
                px(0.0),
                LIBRARY_RAIL.toggle_shadow_offset,
                LIBRARY_RAIL.toggle_shadow_blur,
                px(0.0),
            ))
            .hover(move |style| style.bg(hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.set_tab_shown(section, hidden, cx);
            }))
            .child(
                IconView::new(icon)
                    .size(LIBRARY_RAIL.toggle_icon)
                    .color(colors.text),
            )
            .into_any_element()
    }
}
