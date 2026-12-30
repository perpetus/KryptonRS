//! One Space's card: its name and icon, its tabs, and the handle that moves it.

use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, Font, FontWeight, ImageSource, LineLayout, MouseButton,
    ObjectFit, Pixels, Role, SharedString, Window, canvas, div, img, px, uniform_list,
};
use kr_core::{
    core::ids::{SpaceId, TabId},
    model::{menu::MenuKind, ui_text::library::LibraryText},
    presentation::{
        folders::folder_row_inset,
        library::spaces::{SpaceCard, SpaceRow, SpaceRowKind},
    },
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, ChromeInk, FolderIcon, HoverFill, Icon, IconButton, IconRole,
    color::with_opacity,
    tokens::{library::LIBRARY_SPACES, library_panel::LIBRARY_LIST},
};

use super::{colors::css_shadow, spaces::SpacesSection};
use crate::{
    ShellSession,
    chrome::backdrop::{GRAIN_TEXTURE_PATH, core_color_to_rgba},
    sidebar::tab_row::TabRow,
    workspace::popup::glyph_font_family,
};

/// Stroke of the ring around the hovered add button.
pub(super) const ADD_RING_STROKE: Pixels = px(2.0);
/// Thickness of the line that marks where a tab would land.
const DROP_LINE: Pixels = px(2.0);
const HEADER_ICON_RADIUS: Pixels = px(6.0);
const HEADER_ICON_HOVER: f32 = 0.14;
const EMPTY_ICON_ALPHA: f32 = 0.5;
const FOOTER_OPACITY: f32 = 0.7;

/// Height of a row and the gap under it, as in the sidebar.
pub(super) fn row_slot(cx: &App) -> Pixels {
    let theme = cx.theme();
    theme.resolve_row_height(theme.spacing.tab_height) + theme.spacing.tab_gap
}

impl SpacesSection {
    #[expect(clippy::too_many_arguments, reason = "one card's data and its place")]
    pub(super) fn render_card(
        &self,
        card: &SpaceCard<'_>,
        id: SpaceId,
        left: f32,
        height: f32,
        carried: bool,
        session: &ShellSession,
        cx: &Context<Self>,
    ) -> AnyElement {
        let Some(view) = self.cards.get(&id) else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let ink = session.space_ink(id, cx);
        let radius = theme.corner(|corners| corners.card, LIBRARY_SPACES.card_radius);
        let base = if theme.system.high_contrast {
            theme.palette.window_background
        } else {
            core_color_to_rgba(session.space_gradient(Some(id), cx).base)
        };
        let shadow = if carried {
            css_shadow(
                LIBRARY_SPACES.drag_shadow_color,
                px(0.0),
                LIBRARY_SPACES.drag_shadow_offset,
                LIBRARY_SPACES.drag_shadow_blur,
                px(0.0),
            )
        } else {
            css_shadow(
                LIBRARY_SPACES.shadow_color,
                px(0.0),
                LIBRARY_SPACES.shadow_offset,
                LIBRARY_SPACES.shadow_blur,
                px(0.0),
            )
        };
        let gradient = view
            .backdrop
            .read(cx)
            .shown()
            .map(|frame| frame.image.clone())
            .filter(|_| !theme.system.high_contrast);
        let texture = session.space_texture(id).clamp(0.0, 1.0);
        // The strip clips to rectangles, so each layer rounds itself.
        let background = div()
            .absolute()
            .inset_0()
            .rounded(radius)
            .bg(base)
            .shadow(shadow)
            .when(theme.system.high_contrast, |el| {
                el.border_1().border_color(theme.palette.text)
            })
            .children(gradient.map(|image| {
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Fill)
                    .rounded(radius)
            }))
            .when(texture > 0.0 && !theme.system.high_contrast, |el| {
                el.child(
                    img(ImageSource::Resource(gpui::Resource::Embedded(
                        GRAIN_TEXTURE_PATH.into(),
                    )))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Fill)
                    .rounded(radius)
                    .opacity(texture),
                )
            });
        let name = SharedString::from(card.name.to_owned());
        let element = div()
            .id(("library-space", id.get()))
            .role(Role::ListItem)
            .aria_label(name)
            .aria_selected(card.active)
            .absolute()
            .left(px(left))
            .top_0()
            .w(LIBRARY_SPACES.card_width)
            .h(px(height))
            .flex()
            .flex_col()
            .text_color(ink.text)
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                let next = hovered.then_some(id);
                if *hovered || this.hovered_card == Some(id) {
                    this.hovered_card = next;
                    cx.notify();
                }
            }))
            .child(background)
            .child(self.render_header(card, id, ink, session, cx))
            .child(self.render_rows(id, ink, cx))
            .child(Self::render_card_footer(id, ink, session, cx));
        if carried {
            gpui::scaled(element, LIBRARY_SPACES.drag_scale, gpui::point(0.5, 0.5))
                .into_any_element()
        } else {
            element.into_any_element()
        }
    }

    fn render_header(
        &self,
        card: &SpaceCard<'_>,
        id: SpaceId,
        ink: ChromeInk,
        session: &ShellSession,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let capabilities = session.store().library().capabilities;
        let editable = capabilities.edit_spaces;
        let glyph = card.glyph.to_owned();
        let name = SharedString::from(card.name.to_owned());
        let has_icon = !glyph.is_empty();
        let show_icon = has_icon || (editable && self.hovered_card == Some(id));
        let icon_bounds: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let measured = Rc::clone(&icon_bounds);
        let picked = glyph.clone();
        let hover = with_opacity(ink.text, HEADER_ICON_HOVER);
        let radius = theme.corner(|corners| corners.small, HEADER_ICON_RADIUS);
        let icon = div()
            .id(("library-space-icon", id.get()))
            .role(Role::Button)
            .aria_label(t!("library-space-icon"))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(LIBRARY_SPACES.header_icon_size)
            .rounded(radius)
            .text_size(theme.scale_font(LIBRARY_SPACES.header_glyph_size))
            .when(!has_icon, |el| {
                el.border_1()
                    .border_dashed()
                    .border_color(with_opacity(ink.text, EMPTY_ICON_ALPHA))
            })
            .when(editable, |el| {
                el.child(HoverFill::button(hover, radius))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_icon_picker(id, &picked, icon_bounds.get(), window, cx);
                    }))
            })
            .child(
                canvas(
                    move |area, window, _| measured.set(window.visual_bounds(area)),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .font_family(glyph_font_family(&glyph, theme))
            .child(glyph);
        let renaming = self.renaming.as_ref().filter(|(space, _)| *space == id);
        let label = if let Some((_, input)) = renaming {
            div()
                .flex_1()
                .min_w_0()
                .child(input.clone())
                .into_any_element()
        } else {
            let current = name.clone();
            div()
                .id(("library-space-name", id.get()))
                .role(Role::Button)
                .aria_label(name.clone())
                .aria_description(t!("library-space-rename"))
                .flex_1()
                .min_w_0()
                .truncate()
                .when(editable, |el| {
                    el.on_click(cx.listener(move |this, _, window, cx| {
                        this.start_rename(id, &current, window, cx);
                    }))
                })
                .child(name)
                .into_any_element()
        };
        let header_hover = theme.palette.tab_hover;
        let group = SharedString::from(format!("library-space-header-{}", id.get()));
        div()
            .group(group.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(LIBRARY_SPACES.header_height)
            .mt(LIBRARY_SPACES.header_top)
            .mx(LIBRARY_SPACES.header_inset)
            .mb(LIBRARY_SPACES.header_bottom)
            .gap(LIBRARY_SPACES.header_gap)
            .text_size(theme.scale_font(LIBRARY_SPACES.header_text_size))
            .font_weight(FontWeight::MEDIUM)
            .opacity(LIBRARY_SPACES.header_opacity)
            .child(
                div()
                    .absolute()
                    .top(-LIBRARY_SPACES.header_hover_block)
                    .bottom(-LIBRARY_SPACES.header_hover_block)
                    .left(-LIBRARY_SPACES.header_hover_inline)
                    .right(-LIBRARY_SPACES.header_hover_inline)
                    .rounded(theme.corner(|corners| corners.row, LIBRARY_SPACES.row_radius))
                    .group_hover(group, move |style| style.bg(header_hover)),
            )
            .when(show_icon, |el| el.child(icon))
            .child(label)
            .when(capabilities.edit_themes, |el| {
                el.child(
                    IconButton::new(
                        ("library-space-theme", id.get()),
                        Icon::Standalone("library-paintbrush"),
                        kr_i18n::text(LibraryText::LibraryChangeSpaceTheme.fluent_id()),
                    )
                    .size(LIBRARY_SPACES.button_size)
                    .icon_size(LIBRARY_SPACES.icon_size)
                    .color(ink.icon)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.update_session(cx, move |session, cx| {
                            session.edit_library_space_theme(id, cx);
                        });
                    })),
                )
            })
            .into_any_element()
    }

    fn render_rows(&self, id: SpaceId, ink: ChromeInk, cx: &Context<Self>) -> AnyElement {
        let Some(view) = self.cards.get(&id) else {
            return div().into_any_element();
        };
        let slot = row_slot(cx);
        let count = view.rows.len();
        let (above, below) = {
            let state = view.scroll.0.borrow();
            let offset = state.base_handle.offset().y;
            let limit = state.base_handle.max_offset().y;
            (offset < px(0.0), offset > -limit && limit > px(0.0))
        };
        let line = |shown: bool| {
            with_opacity(
                ink.text,
                if shown {
                    LIBRARY_SPACES.scroll_line_opacity
                } else {
                    0.0
                },
            )
        };
        let bounds = Rc::clone(&view.list_bounds);
        let drop = self
            .tab_drag
            .filter(|drag| drag.moving)
            .and_then(|drag| drag.over)
            .filter(|over| over.space == id);
        let scrolled = view.scroll.0.borrow().base_handle.offset().y;
        let accent = cx.theme().accent;
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(
                canvas(
                    move |area, window, _| bounds.set(window.visual_bounds(area)),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(
                uniform_list(
                    ("library-space-rows", id.get()),
                    count,
                    cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                        this.render_range(id, range, slot, ink, window, cx)
                    }),
                )
                .track_scroll(&view.scroll)
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(LIBRARY_SPACES.scroll_line_width)
                    .bg(line(above)),
            )
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .w_full()
                    .h(LIBRARY_SPACES.scroll_line_width)
                    .bg(line(below)),
            )
            .when_some(drop, |el, over| {
                el.child(
                    div()
                        .absolute()
                        .top(slot * over.row as f32 + scrolled - DROP_LINE / 2.0)
                        .left(LIBRARY_SPACES.divider_inset)
                        .right(LIBRARY_SPACES.divider_inset)
                        .h(DROP_LINE)
                        .rounded_full()
                        .bg(accent),
                )
            })
            .into_any_element()
    }

    fn render_range(
        &self,
        id: SpaceId,
        range: std::ops::Range<usize>,
        slot: Pixels,
        ink: ChromeInk,
        window: &Window,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let (Some(session), Some(view)) = (self.session.upgrade(), self.cards.get(&id)) else {
            return Vec::new();
        };
        let session = session.read(cx);
        let store = session.store();
        let count = view.rows.len();
        range
            .filter_map(|place| {
                let position = *view.rows.get(place)?;
                let row = self.spaces.row_at(
                    position,
                    store.folders(),
                    store.tabs(),
                    store.multi_page(),
                )?;
                Some(self.render_row(id, row, place, count, slot, ink, session, window, cx))
            })
            .collect()
    }

    #[expect(clippy::too_many_arguments, reason = "one row's data and its frame")]
    fn render_row(
        &self,
        space: SpaceId,
        row: SpaceRow<'_>,
        place: usize,
        count: usize,
        slot: Pixels,
        ink: ChromeInk,
        session: &ShellSession,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let title = SharedString::from(row.title.to_owned());
        let bounds: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let measured = Rc::clone(&bounds);
        let content = match row.kind {
            SpaceRowKind::Folder { id, glyph } => {
                let collapsed = self.folders.get(&id).copied().unwrap_or_else(|| {
                    session
                        .store()
                        .folders()
                        .find(id)
                        .is_some_and(|folder| folder.collapsed)
                });
                let hover = theme.palette.tab_hover;
                let radius = theme.resolve_radius(theme.radii.tab);
                div()
                    .id(("library-space-folder", id.get()))
                    .role(Role::Button)
                    .aria_label(title.clone())
                    .aria_expanded(!collapsed)
                    .relative()
                    .flex()
                    .size_full()
                    .items_center()
                    .gap(theme.spacing.tab_icon_gap)
                    .pl(px(folder_row_inset(row.depth)))
                    .pr(theme.spacing.tab_padding)
                    .rounded(radius)
                    .child(HoverFill::new(hover, radius))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_folder(id, cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let bounds = bounds.get();
                            this.update_session(cx, move |session, cx| {
                                let anchor = session.library_bounds_to_frame(bounds);
                                session.request_folder_menu(id, anchor, anchor, cx);
                            });
                        }),
                    )
                    .child(
                        FolderIcon::new(("library-folder-icon", id.get()))
                            .open(!collapsed)
                            .size(kr_ui::tokens::tabs::FOLDER.size)
                            .animate(theme.animations_enabled(cx))
                            .glyph(
                                (!glyph.is_empty()).then(|| SharedString::from(glyph.to_owned())),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(theme.scale_font(theme.typography.size))
                            .font_weight(FontWeight::MEDIUM)
                            .child(title),
                    )
                    .into_any_element()
            }
            SpaceRowKind::Tab {
                id,
                image,
                active,
                movable,
                ..
            } => self.render_tab(
                space,
                id,
                TabRow::new(
                    id,
                    place,
                    title.clone(),
                    self.title_line(&title, window, cx),
                )
                .chrome_ink(ink)
                .favicon(image.and_then(|image| session.resolve_image(image)))
                .active(active)
                .depth_inset(folder_row_inset(row.depth))
                .position(place + 1, count),
                movable,
                bounds,
                cx,
            ),
        };
        div()
            .relative()
            .w_full()
            .h(slot)
            .pb(theme.spacing.tab_gap)
            .px(theme.spacing.sidebar_padding)
            .child(
                canvas(
                    move |area, window, _| measured.set(window.visual_bounds(area)),
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(content)
            .into_any_element()
    }

    /// A tab's title as the row draws it, fading out where it ends.
    fn title_line(
        &self,
        title: &SharedString,
        window: &Window,
        cx: &App,
    ) -> Option<(Arc<LineLayout>, f32, f32)> {
        let typography = &cx.theme().typography;
        let font = Font {
            family: typography.family.clone(),
            ..Font::default()
        };
        let size = cx.theme().scale_font(typography.size);
        (!title.is_empty()).then(|| self.titles.borrow_mut().shape(title, size, &font, window))
    }

    fn render_tab(
        &self,
        space: SpaceId,
        id: TabId,
        row: TabRow,
        movable: bool,
        bounds: Rc<Cell<Bounds<Pixels>>>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let section = cx.weak_entity();
        let row = row
            .on_activate(cx.listener(move |this, _, _, cx| {
                if this.carried_tab() {
                    return;
                }
                this.update_session(cx, move |session, cx| {
                    session.dismiss_library(cx);
                    let browser = Rc::clone(session.browser());
                    cx.defer(move |cx| browser.activate_tab(id, cx));
                });
            }))
            .on_close(cx.listener(move |this, _, _, cx| {
                this.update_session(cx, move |session, cx| {
                    let browser = Rc::clone(session.browser());
                    cx.defer(move |cx| browser.close_tab(id, cx));
                });
            }))
            .on_context_menu(
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let full = event.modifiers.shift;
                    let bounds = bounds.get();
                    this.update_session(cx, move |session, cx| {
                        let anchor = session.library_bounds_to_frame(bounds);
                        let _request =
                            session.request_menu(MenuKind::Tab, id.get(), anchor, full, cx);
                    });
                }),
            );
        let row = if movable {
            row.on_drag_press(move |_, position, _, _, _, _: &mut Window, cx: &mut App| {
                let _closed = section.update(cx, |this, _| this.press_tab(id, space, position));
            })
        } else {
            row
        };
        let carried = self
            .tab_drag
            .is_some_and(|drag| drag.moving && drag.tab == id);
        div()
            .size_full()
            .when(carried, |el| el.opacity(LIBRARY_LIST.disabled_opacity))
            .child(row)
            .into_any_element()
    }

    /// The carried tab, following the pointer over every card.
    pub(super) fn render_ghost(
        &self,
        session: &ShellSession,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let drag = self.tab_drag.filter(|drag| drag.moving)?;
        let tab = session.store().tabs().find(drag.tab)?;
        let theme = cx.theme();
        let origin = self.strip_origin();
        let icon = tab.favicon.and_then(|image| session.resolve_image(image));
        let title: SharedString = if tab.title.is_empty() {
            tab.url.clone().into()
        } else {
            tab.title.clone().into()
        };
        Some(
            div()
                .absolute()
                .left(drag.pointer.x - origin.x + LIBRARY_SPACES.header_gap)
                .top(drag.pointer.y - origin.y)
                .w(LIBRARY_SPACES.card_width - LIBRARY_SPACES.card_padding)
                .h(theme.resolve_row_height(theme.spacing.tab_height))
                .flex()
                .items_center()
                .gap(theme.spacing.tab_icon_gap)
                .px(theme.spacing.tab_padding)
                .rounded(theme.resolve_radius(theme.radii.tab))
                .bg(theme.palette.overlay)
                .text_color(theme.palette.text)
                .shadow(css_shadow(
                    LIBRARY_SPACES.drag_shadow_color,
                    px(0.0),
                    LIBRARY_SPACES.drag_shadow_offset,
                    LIBRARY_SPACES.drag_shadow_blur,
                    px(0.0),
                ))
                .children(icon.map(|icon| {
                    img(icon)
                        .size(theme.spacing.icon_size)
                        .object_fit(ObjectFit::Contain)
                }))
                .child(div().flex_1().min_w_0().truncate().child(title))
                .into_any_element(),
        )
    }

    fn render_card_footer(
        id: SpaceId,
        ink: ChromeInk,
        session: &ShellSession,
        cx: &Context<Self>,
    ) -> AnyElement {
        let library = session.store().library();
        let movable =
            library.capabilities.move_spaces && session.store().workspaces().spaces().len() > 1;
        let bounds: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let measured = Rc::clone(&bounds);
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .pt(LIBRARY_SPACES.footer_top)
            .px(LIBRARY_SPACES.header_inset)
            .pb(LIBRARY_SPACES.footer_bottom)
            .opacity(FOOTER_OPACITY)
            .child(if movable {
                div()
                    .id(("library-space-handle", id.get()))
                    .cursor_grab()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.start_card_drag(id, event.position.x, cx);
                        }),
                    )
                    .child(
                        IconButton::new(
                            ("library-space-move", id.get()),
                            Icon::Standalone("library-move"),
                            kr_i18n::text(LibraryText::LibraryMoveSpace.fluent_id()),
                        )
                        .size(LIBRARY_SPACES.button_size)
                        .icon_size(LIBRARY_SPACES.icon_size)
                        .color(ink.icon),
                    )
                    .into_any_element()
            } else {
                div().into_any_element()
            })
            .child(
                div()
                    .relative()
                    .child(
                        canvas(
                            move |area, window, _| measured.set(window.visual_bounds(area)),
                            |_, (), _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .child(
                        IconButton::new(
                            ("library-space-options", id.get()),
                            Icon::Role(IconRole::More),
                            kr_i18n::text(LibraryText::LibrarySpaceOptions.fluent_id()),
                        )
                        .size(LIBRARY_SPACES.button_size)
                        .icon_size(LIBRARY_SPACES.icon_size)
                        .color(ink.icon)
                        .on_click(cx.listener(
                            move |this, event: &gpui::ClickEvent, _, cx| {
                                let full = event.modifiers().shift;
                                let bounds = bounds.get();
                                this.update_session(cx, move |session, cx| {
                                    let anchor = session.library_bounds_to_frame(bounds);
                                    let _request = session.request_menu(
                                        MenuKind::Space,
                                        id.get(),
                                        anchor,
                                        full,
                                        cx,
                                    );
                                });
                            },
                        )),
                    ),
            )
            .into_any_element()
    }
}
