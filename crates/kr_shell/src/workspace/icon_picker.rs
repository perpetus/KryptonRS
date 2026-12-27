//! Workspace icon & emoji picker popup (`workspace_icon_picker.cpp`,
//! `workspace_picker_tabs.cpp`, `WORKSPACE_PICKER`, `WORKSPACE_PICKER_TABS`).

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, ElementId, Entity, Focusable as _, FontWeight, IntoElement,
    Pixels, Render, Rgba, Role, SharedString, Subscription, UniformListScrollHandle, WeakEntity,
    Window, canvas, div, px, uniform_list,
};
use kr_core::{
    core::geometry::Rect,
    model::workspace_symbols::{
        DEFAULT_WORKSPACE_SYMBOL, workspace_symbol_matches, workspace_symbols,
    },
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, ControlPaint, FocusStop, Icon, IconButton, IconRole, IconSurface, IconView,
    TextInput, TextInputPolicy, TextInputVariant,
    tokens::workspace::{SPACE_CREATION, WORKSPACE_PICKER, WORKSPACE_PICKER_TABS},
};

use crate::{ShellSession, TextInputSurface, host::ShellHost};

use super::popup::{
    AnchoredCardPopup, FlyoutAfterOpenHook, FlyoutGeometry, FlyoutWindowController,
    glyph_font_family,
};

const PICKER_GRID_COLUMNS: usize = 6;
const PICKER_SEARCH_HEIGHT_DIP: f32 = 30.0;
const PICKER_HEADER_HEIGHT_DIP: f32 = 36.0;
const MAX_TYPED_EMOJI_BYTES: usize = 35;

type SelectionChangedCallback = Box<dyn Fn(&str, &mut App)>;
type CloseCallback = Box<dyn Fn(&mut App)>;

/// Reusable workspace & tab symbol picker button + popup grid with tabs
/// (`Emoji` / `Icons`), live search, custom typed emoji support, and optional
/// clear button (`allow_empty`).
pub(crate) struct WorkspaceIconPicker {
    id_prefix: SharedString,
    session: WeakEntity<ShellSession>,
    allow_empty: bool,
    icons_only: bool,
    compact: bool,
    compact_width: Pixels,
    compact_height: Pixels,
    keep_open_on_selection: bool,
    preview_glyph_size: Pixels,
    outline_ink: Option<Rgba>,
    value: String,
    query: String,
    shows_icons: bool,
    typed_emoji: Option<String>,
    filtered_emoji: Vec<usize>,
    filtered_icons: Vec<usize>,
    emoji_scroll: UniformListScrollHandle,
    icons_scroll: UniformListScrollHandle,
    search: Entity<TextInput>,
    button_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    flyout: FlyoutWindowController,
    on_selection_changed: Option<SelectionChangedCallback>,
    on_close: Option<CloseCallback>,
    search_focus_sub: Option<Subscription>,
}

impl WorkspaceIconPicker {
    #[must_use]
    pub(crate) fn new(
        id_prefix: impl Into<SharedString>,
        session: WeakEntity<ShellSession>,
        host: Rc<dyn ShellHost>,
        allow_empty: bool,
        icons_only: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let id_prefix: SharedString = id_prefix.into();
        let initial_value = if allow_empty {
            String::new()
        } else {
            DEFAULT_WORKSPACE_SYMBOL.to_owned()
        };

        let weak_change = cx.weak_entity();
        let search = cx.new(|cx| {
            let mut input = TextInput::new(
                ElementId::Name(format!("{id_prefix}-search").into()),
                t!("workspace-search-icons"),
                cx,
            );
            input.set_variant(TextInputVariant::Bare, cx);
            // `workspace_icon_picker.cpp:171`: standard TextBox keeps spell check on.
            input.set_policy(TextInputPolicy::default(), cx);
            input.on_change(move |text, _window, cx| {
                let Some(picker) = weak_change.upgrade() else {
                    return;
                };
                let owned = text.to_owned();
                cx.defer(move |cx| {
                    picker.update(cx, |this, cx| {
                        this.apply_filter(&owned, cx);
                    });
                });
            });
            input
        });

        let mut picker = Self {
            id_prefix,
            session: session.clone(),
            allow_empty,
            icons_only,
            compact: false,
            compact_width: WORKSPACE_PICKER.preview_width,
            compact_height: WORKSPACE_PICKER.preview_height,
            keep_open_on_selection: false,
            preview_glyph_size: WORKSPACE_PICKER.icon_size,
            outline_ink: None,
            value: initial_value,
            query: String::new(),
            shows_icons: icons_only,
            typed_emoji: None,
            filtered_emoji: Vec::new(),
            filtered_icons: Vec::new(),
            emoji_scroll: UniformListScrollHandle::new(),
            icons_scroll: UniformListScrollHandle::new(),
            search,
            button_bounds: Rc::new(Cell::new(None)),
            flyout: FlyoutWindowController::new(session, host),
            on_selection_changed: None,
            on_close: None,
            search_focus_sub: None,
        };
        picker.refilter_indices();
        picker.sync_tab_from_value();
        picker
    }

    pub(crate) fn set_on_selection_changed(&mut self, callback: impl Fn(&str, &mut App) + 'static) {
        self.on_selection_changed = Some(Box::new(callback));
    }

    pub(crate) fn set_on_close(&mut self, callback: impl Fn(&mut App) + 'static) {
        self.on_close = Some(Box::new(callback));
    }

    pub(crate) fn set_compact_button(
        &mut self,
        width: Pixels,
        height: Pixels,
        keep_open_on_selection: bool,
        preview_glyph_size: Pixels,
        cx: &mut Context<Self>,
    ) {
        self.compact = true;
        self.compact_width = width;
        self.compact_height = height;
        self.keep_open_on_selection = keep_open_on_selection;
        self.preview_glyph_size = preview_glyph_size;
        cx.notify();
    }

    pub(crate) fn set_outline_ink(&mut self, color: Option<Rgba>, cx: &mut Context<Self>) {
        if self.outline_ink != color {
            self.outline_ink = color;
            cx.notify();
        }
    }

    #[must_use]
    pub(crate) fn value(&self) -> &str {
        &self.value
    }

    #[must_use]
    pub(crate) fn owns_input(&self) -> bool {
        self.flyout.is_open()
    }

    pub(crate) fn set_value(&mut self, value: &str, notify_listener: bool, cx: &mut Context<Self>) {
        let normalized = if value.is_empty() && !self.allow_empty {
            DEFAULT_WORKSPACE_SYMBOL
        } else {
            value
        };
        let changed = self.value != normalized;
        if changed {
            self.value.clear();
            self.value.push_str(normalized);
            self.sync_tab_from_value();
            cx.notify();
            self.flyout.notify_content(cx);
            if notify_listener && let Some(cb) = self.on_selection_changed.as_ref() {
                cb(&self.value, cx);
            }
        }
    }

    pub(crate) fn close(&mut self, cx: &mut Context<Self>) {
        self.release_search_focus(cx);
        self.flyout.hide(cx);
        cx.notify();
    }

    pub(crate) fn destroy(&self, cx: &mut App) {
        self.flyout.destroy(cx);
    }

    fn release_search_focus(&self, cx: &mut App) {
        if let Some(session_entity) = self.session.upgrade() {
            session_entity.update(cx, |s, cx| {
                s.release_text_input(TextInputSurface::Popup, cx);
            });
        }
    }

    fn dismiss_from_popup(&mut self, cx: &mut Context<Self>) {
        let was_open = self.flyout.is_open();
        self.release_search_focus(cx);
        self.flyout.hide(cx);
        if was_open {
            cx.notify();
            if let Some(cb) = self.on_close.as_ref() {
                cb(cx);
            }
        }
    }

    fn sync_tab_from_value(&mut self) {
        if self.icons_only {
            self.shows_icons = true;
        } else if !self.value.is_empty() {
            self.shows_icons = is_fluent_icon(&self.value);
        }
    }

    fn apply_filter(&mut self, query: &str, cx: &mut Context<Self>) {
        if self.query == query {
            return;
        }
        self.query.clear();
        self.query.push_str(query);
        self.refilter_indices();
        self.flyout.notify_content(cx);
    }

    fn refilter_indices(&mut self) {
        self.filtered_emoji.clear();
        self.filtered_icons.clear();
        self.typed_emoji = None;
        for (index, symbol) in workspace_symbols().iter().enumerate() {
            if workspace_symbol_matches(symbol, &self.query) {
                if symbol.icon {
                    if kr_ui::offers_symbol(symbol.value) {
                        self.filtered_icons.push(index);
                    }
                } else {
                    self.filtered_emoji.push(index);
                }
            }
        }
        if self.filtered_emoji.is_empty() && is_typed_emoji(&self.query) {
            self.typed_emoji = Some(self.query.clone());
        }
    }

    fn select_tab(&mut self, icons: bool, cx: &mut Context<Self>) {
        let target = if self.icons_only { true } else { icons };
        if self.shows_icons != target {
            self.shows_icons = target;
            self.flyout.notify_content(cx);
        }
    }

    fn choose_symbol(&mut self, value: &str, cx: &mut Context<Self>) {
        self.set_value(value, true, cx);
        if !self.keep_open_on_selection {
            self.dismiss_from_popup(cx);
        }
    }

    fn open_popup(&self, window: &Window, cx: &mut Context<Self>) {
        if let Some(bounds) = self.button_bounds.get() {
            self.open_at(bounds, window, cx);
        }
    }

    pub(crate) fn keep_open_on_pick(&mut self) {
        self.keep_open_on_selection = true;
    }

    pub(crate) fn open_at(&self, bounds: Bounds<Pixels>, window: &Window, cx: &mut Context<Self>) {
        if self.flyout.is_open() {
            return;
        }
        let theme = cx.theme().clone();
        let pad = f32::from(theme.sizes.menu.padding) * 2.0
            + f32::from(theme.sizes.menu.border_width) * 2.0;
        let card_w = f32::from(WORKSPACE_PICKER_TABS.width) + pad;
        let card_h = PICKER_HEADER_HEIGHT_DIP
            + PICKER_SEARCH_HEIGHT_DIP
            + f32::from(WORKSPACE_PICKER.gap)
            + f32::from(WORKSPACE_PICKER.max_height)
            + pad;
        let radius = f32::from(theme.resolve_radius(theme.sizes.menu.radius));
        let border_w = f32::from(theme.sizes.menu.border_width);
        let geometry = FlyoutGeometry::compute(card_w, card_h, radius, border_w, window, cx);

        let weak_self = cx.weak_entity();
        let builder: super::popup::FlyoutContentBuilder = Rc::new(
            move |_popup_window, popup_cx: &mut Context<AnchoredCardPopup>| {
                let Some(picker) = weak_self.upgrade() else {
                    return div().into_any_element();
                };
                render_picker_flyout_content(&picker, popup_cx)
            },
        );

        let weak_dismiss = cx.weak_entity();
        let on_dismiss: super::popup::FlyoutDismissCallback = Rc::new(move |cx| {
            drop(weak_dismiss.update(cx, Self::dismiss_from_popup));
        });

        let weak_init = cx.weak_entity();
        let after_open: Option<FlyoutAfterOpenHook> =
            Some(Rc::new(move |popup_view, popup_window, popup_cx| {
                let popup_entity = popup_cx.entity().downgrade();
                if let Some(picker) = weak_init.upgrade() {
                    picker.update(popup_cx, |this, cx| {
                        let focus_handle = this.search.focus_handle(cx);
                        let session = this.session.clone();
                        let popup_in = popup_entity.clone();
                        let sub_in =
                            cx.on_focus_in(&focus_handle, popup_window, move |_, _, cx| {
                                if let Some(s) = session.upgrade() {
                                    s.update(cx, |s, cx| {
                                        s.publish_text_input(Some(TextInputSurface::Popup), cx);
                                    });
                                }
                                drop(popup_in.update(cx, |p, _| p.set_text_input_active(true)));
                            });
                        let session_out = this.session.clone();
                        let popup_out = popup_entity;
                        let sub_out =
                            cx.on_focus_out(&focus_handle, popup_window, move |_, _, _, cx| {
                                if let Some(s) = session_out.upgrade() {
                                    s.update(cx, |s, cx| {
                                        s.release_text_input(TextInputSurface::Popup, cx);
                                    });
                                }
                                drop(popup_out.update(cx, |p, _| p.set_text_input_active(false)));
                            });
                        this.search_focus_sub = Some(Subscription::join(sub_in, sub_out));
                        if !this.shows_icons {
                            focus_handle.focus(popup_window, cx);
                            if let Some(s) = this.session.upgrade() {
                                s.update(cx, |s, cx| {
                                    s.publish_text_input(Some(TextInputSurface::Popup), cx);
                                });
                            }
                            popup_view.set_text_input_active(true);
                        }
                    });
                }
            }));

        let anchor_rect = Rect {
            x: f32::from(bounds.origin.x),
            y: f32::from(bounds.origin.y),
            width: f32::from(bounds.size.width),
            height: f32::from(bounds.size.height),
        };
        self.flyout.open(
            window.window_handle(),
            anchor_rect,
            false,
            geometry,
            builder,
            on_dismiss,
            after_open,
            cx,
        );
        cx.notify();
    }
}

impl Render for WorkspaceIconPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let label = t!("workspace-choose-icon");
        let empty = self.value.is_empty();
        let display_glyph: SharedString = if empty && !self.compact {
            SharedString::from("\u{E8B7}")
        } else {
            SharedString::from(self.value.clone())
        };
        let font = glyph_font_family(&display_glyph, theme);
        let bounds_slot = Rc::clone(&self.button_bounds);
        let probe = canvas(
            move |bounds, _, _| {
                bounds_slot.set(Some(bounds));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0();

        let button_radius = theme.corner(
            |corners| corners.button,
            SPACE_CREATION.choice_button_radius,
        );
        let paint = theme.button_paint_or(ControlPaint::krypton(
            theme.palette.pill,
            theme.palette.tab_hover,
            theme.menu.border,
        ));
        let hover_bg = if self.compact {
            theme.palette.tab_hover
        } else {
            paint.hover
        };
        let show_outline = self.compact && empty;
        let outline_color = self.outline_ink.unwrap_or(theme.chrome_ink.muted);

        let button = div()
            .id(ElementId::Name(
                format!("{}-picker-btn", self.id_prefix).into(),
            ))
            .role(Role::Button)
            .aria_label(label)
            .relative()
            .w(self.compact_width)
            .h(self.compact_height)
            .rounded(button_radius)
            .when(!self.compact, |el| {
                el.bg(paint.rest)
                    .border(theme.sizes.menu.border_width)
                    .border_color(paint.border)
                    .px(px(8.0))
            })
            .hover(move |style| style.bg(hover_bg))
            .flex()
            .items_center()
            .justify_center()
            .gap(WORKSPACE_PICKER.gap)
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_popup(window, cx);
            }))
            .child(probe)
            .when(show_outline, |el| {
                el.child(
                    div()
                        .absolute()
                        .inset(px(-f32::from(SPACE_CREATION.icon_outline_pad)))
                        .rounded(button_radius)
                        .border(SPACE_CREATION.icon_outline_width)
                        .border_color(outline_color),
                )
            })
            .child(
                div()
                    .flex_none()
                    .font_family(font)
                    .text_size(self.preview_glyph_size)
                    .text_color(theme.chrome_ink.icon)
                    .child(display_glyph),
            )
            .when(!self.compact, |el| {
                el.child(
                    IconView::new(Icon::Role(IconRole::ChevronDown))
                        .size(WORKSPACE_PICKER.chevron_size)
                        .color(theme.chrome_ink.muted)
                        .surface(IconSurface::Chrome),
                )
            });

        let button = FocusStop::new(button, button_radius);
        if self.compact {
            return button.into_any_element();
        }

        div()
            .flex()
            .flex_col()
            .gap(WORKSPACE_PICKER.gap)
            .child(
                div()
                    .font_family(theme.typography.family.clone())
                    .text_size(theme.scale_font(theme.typography.size))
                    .text_color(theme.chrome_ink.text)
                    .child(t!("workspace-glyph")),
            )
            .child(button)
            .into_any_element()
    }
}

fn render_picker_flyout_content(picker: &Entity<WorkspaceIconPicker>, cx: &App) -> AnyElement {
    let theme = cx.theme().clone();
    let (
        id_prefix,
        allow_empty,
        icons_only,
        shows_icons,
        search,
        emoji_count,
        icons_count,
        scroll_emoji,
        scroll_icons,
    ) = {
        let guard = picker.read(cx);
        let emoji_total = guard.filtered_emoji.len() + usize::from(guard.typed_emoji.is_some());
        (
            guard.id_prefix.clone(),
            guard.allow_empty,
            guard.icons_only,
            guard.shows_icons,
            guard.search.clone(),
            emoji_total,
            guard.filtered_icons.len(),
            guard.emoji_scroll.clone(),
            guard.icons_scroll.clone(),
        )
    };

    let tab_fill = if theme.system.high_contrast {
        theme.palette.tab_hover
    } else {
        let c = theme.chrome_ink.text;
        Rgba {
            a: WORKSPACE_PICKER_TABS.contrast_fill_opacity,
            ..c
        }
    };
    let hover = theme.palette.tab_hover;
    let tab_font_size = theme.scale_font(WORKSPACE_PICKER_TABS.tab_text_size);

    let tab_btn = |id_suffix: &str, label: SharedString, active: bool, target_icons: bool| {
        let picker_weak = picker.downgrade();
        div()
            .id(ElementId::Name(format!("{id_prefix}-{id_suffix}").into()))
            .role(Role::Tab)
            .aria_label(label.clone())
            .aria_selected(active)
            .min_h(WORKSPACE_PICKER_TABS.tab_min_height)
            .px(WORKSPACE_PICKER_TABS.tab_padding)
            .rounded(
                cx.theme()
                    .corner(|corners| corners.small, WORKSPACE_PICKER_TABS.tab_radius),
            )
            .when(active, |el| el.bg(tab_fill))
            .hover(move |s| s.bg(hover))
            .flex()
            .items_center()
            .justify_center()
            .font_family(theme.typography.family.clone())
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(tab_font_size)
            .text_color(theme.chrome_ink.text)
            .on_click(move |_, _, cx| {
                if let Some(p) = picker_weak.upgrade() {
                    p.update(cx, |this, cx| this.select_tab(target_icons, cx));
                }
            })
            .child(label)
    };

    let remove_btn = if allow_empty {
        let picker_weak = picker.downgrade();
        IconButton::new(
            ElementId::Name(format!("{id_prefix}-remove-icon").into()),
            Icon::Role(IconRole::Remove),
            t!("workspace-remove-icon"),
        )
        .size(WORKSPACE_PICKER_TABS.side_slot)
        .icon_size(theme.spacing.icon_size)
        .color(theme.chrome_ink.icon)
        .surface(IconSurface::Menu)
        .on_click(move |_, _, cx| {
            if let Some(p) = picker_weak.upgrade() {
                p.update(cx, |this, cx| this.choose_symbol("", cx));
            }
        })
        .into_any_element()
    } else {
        div()
            .size(WORKSPACE_PICKER_TABS.side_slot)
            .into_any_element()
    };

    let header = div()
        .w_full()
        .px(WORKSPACE_PICKER_TABS.header_inline)
        .py(WORKSPACE_PICKER_TABS.header_block)
        .flex()
        .items_center()
        .justify_between()
        .child(div().size(WORKSPACE_PICKER_TABS.side_slot))
        .child(
            div()
                .flex()
                .items_center()
                .gap(WORKSPACE_PICKER_TABS.tab_gap)
                .when(!icons_only, |el| {
                    el.child(tab_btn(
                        "tab-emoji",
                        t!("workspace-emoji"),
                        !shows_icons,
                        false,
                    ))
                })
                .child(tab_btn(
                    "tab-icons",
                    t!("workspace-icons"),
                    shows_icons,
                    true,
                )),
        )
        .child(remove_btn);

    let search_paint = theme.field_paint(theme.palette.pill, theme.menu.border);
    let search_row = div()
        .w_full()
        .h(px(PICKER_SEARCH_HEIGHT_DIP))
        .px(px(8.0))
        .mb(WORKSPACE_PICKER.gap)
        .rounded(
            cx.theme()
                .corner(|corners| corners.field, WORKSPACE_PICKER_TABS.tab_radius),
        )
        .bg(search_paint.rest)
        .border(theme.sizes.menu.border_width)
        .border_color(search_paint.border)
        .flex()
        .items_center()
        .child(div().flex_1().min_w_0().child(search));

    let item_count = if shows_icons {
        icons_count
    } else {
        emoji_count
    };
    let row_count = item_count.div_ceil(PICKER_GRID_COLUMNS);
    let scroll_handle = if shows_icons {
        scroll_icons
    } else {
        scroll_emoji
    };
    let picker_for_rows = picker.downgrade();

    let grid = div().w_full().flex_1().min_h_0().child(
        uniform_list(
            ElementId::Name(format!("{id_prefix}-symbol-grid").into()),
            row_count,
            move |range, _window, cx| {
                let Some(p) = picker_for_rows.upgrade() else {
                    return Vec::new();
                };
                render_symbol_rows(&p, shows_icons, range, cx)
            },
        )
        .track_scroll(&scroll_handle)
        .size_full(),
    );

    div()
        .size_full()
        .p(theme.sizes.menu.padding)
        .flex()
        .flex_col()
        .child(header)
        .child(search_row)
        .child(grid)
        .into_any_element()
}

fn render_symbol_rows(
    picker: &Entity<WorkspaceIconPicker>,
    shows_icons: bool,
    range: std::ops::Range<usize>,
    cx: &App,
) -> Vec<AnyElement> {
    let theme = cx.theme().clone();
    let guard = picker.read(cx);
    let symbols = workspace_symbols();
    let hover = theme.palette.tab_hover;
    let selected_bg = theme.palette.tab_active;
    let icon_ink = theme.chrome_ink.icon;
    let cell = WORKSPACE_PICKER.cell_size;
    let radius = cx
        .theme()
        .corner(|corners| corners.small, WORKSPACE_PICKER_TABS.tab_radius);

    let mut out = Vec::with_capacity(range.len());
    for row_idx in range {
        let start = row_idx * PICKER_GRID_COLUMNS;
        let mut cells = Vec::with_capacity(PICKER_GRID_COLUMNS);
        for offset in 0..PICKER_GRID_COLUMNS {
            let item_idx = start + offset;
            let entry: Option<(String, SharedString, bool)> = if shows_icons {
                guard
                    .filtered_icons
                    .get(item_idx)
                    .and_then(|&idx| symbols.get(idx))
                    .map(|s| (s.value.to_owned(), SharedString::from(s.label), true))
            } else if let Some(&idx) = guard.filtered_emoji.get(item_idx) {
                symbols
                    .get(idx)
                    .map(|s| (s.value.to_owned(), SharedString::from(s.label), false))
            } else if item_idx == guard.filtered_emoji.len() {
                guard
                    .typed_emoji
                    .as_ref()
                    .map(|typed| (typed.clone(), SharedString::from(typed.clone()), false))
            } else {
                None
            };

            let Some((val, label, is_icon)) = entry else {
                break;
            };
            let active = guard.value == val;
            let font = if is_icon {
                theme.typography.icon_family.clone()
            } else {
                theme.typography.emoji_family.clone()
            };
            let picker_click = picker.downgrade();
            let chosen = val.clone();
            cells.push(
                div()
                    .id(ElementId::Name(
                        format!("{}-sym-{row_idx}-{offset}", guard.id_prefix).into(),
                    ))
                    .role(Role::Button)
                    .aria_label(label)
                    .aria_selected(active)
                    .size(cell)
                    .rounded(radius)
                    .when(active, |el| el.bg(selected_bg))
                    .hover(move |s| s.bg(hover))
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family(font)
                    .text_size(WORKSPACE_PICKER.icon_size)
                    .text_color(icon_ink)
                    .on_click(move |_, _, cx| {
                        let Some(p) = picker_click.upgrade() else {
                            return;
                        };
                        let picked = chosen.clone();
                        cx.defer(move |cx| {
                            p.update(cx, |this, cx| this.choose_symbol(&picked, cx));
                        });
                    })
                    .child(SharedString::from(val))
                    .into_any_element(),
            );
        }

        out.push(
            div()
                .w_full()
                .pb(WORKSPACE_PICKER.gap)
                .flex()
                .items_center()
                .gap(WORKSPACE_PICKER.gap)
                .children(cells)
                .into_any_element(),
        );
    }
    out
}

fn is_fluent_icon(glyph: &str) -> bool {
    let mut chars = glyph.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some(ch), None) if ('\u{E000}'..='\u{F8FF}').contains(&ch)
    )
}

fn is_typed_emoji(query: &str) -> bool {
    !query.is_empty()
        && query.len() <= MAX_TYPED_EMOJI_BYTES
        && query
            .bytes()
            .all(|b| b >= 0x80 || !(b.is_ascii_alphanumeric() || b.is_ascii_whitespace()))
}
