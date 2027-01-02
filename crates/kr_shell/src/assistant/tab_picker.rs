//! The menu that adds open tabs to a question. It stays open, so that the user
//! can add several.

use std::{ops::Range, sync::Arc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Entity, EntityInputHandler as _, Focusable as _, KeyDownEvent,
    ObjectFit, Render, RenderImage, Role, ScrollStrategy, SharedString, Subscription,
    UniformListScrollHandle, WeakEntity, Window, div, img, size, uniform_list,
};
use kr_core::{core::ids::TabId, state::chat_pages::ChatField};
use kr_ui::{
    ActiveTheme as _, Icon, IconRole, IconSurface, IconView, TextInput,
    tokens::{chat_bar::CHAT_BAR, model_picker::MODEL_PICKER, tab_picker::TAB_PICKER},
};

use super::menu_parts::{menu_control, search_field, search_row};
use crate::{
    ShellSession,
    command_bar::bar_menu::{MenuContent, MenuPanel},
};

struct Row {
    tab: TabId,
    title: SharedString,
    site: SharedString,
    icon: Option<Arc<RenderImage>>,
    /// Comes along with the question.
    brought: bool,
}

pub(crate) struct TabPicker {
    session: WeakEntity<ShellSession>,
    field: ChatField,
    search: Entity<TextInput>,
    text: String,
    rows: Vec<Row>,
    lit: Option<usize>,
    scroll: UniformListScrollHandle,
    _changes: Subscription,
}

fn rows(session: &ShellSession, field: ChatField, search: &str) -> Vec<Row> {
    let store = session.store();
    let brought = store.chat_pages(field);
    let found = store.tabs_to_bring(search).into_iter();
    found
        .filter_map(|row| {
            let tab = row.tab?;
            Some(Row {
                tab,
                title: row.contents.into(),
                site: row.description.into(),
                icon: row.icon.and_then(|icon| session.resolve_image(icon)),
                brought: brought.contains(&tab),
            })
        })
        .collect()
}

impl TabPicker {
    /// The menu for the question in `field`. Nothing without a page to add.
    pub(crate) fn open(
        session: &Entity<ShellSession>,
        field: ChatField,
        cx: &mut App,
    ) -> Option<MenuContent> {
        let guard = session.read(cx);
        let rows = rows(guard, field, "");
        if rows.is_empty() {
            return None;
        }
        let changed = match field {
            ChatField::SearchBar => guard.command_bar_signal(),
            ChatField::Chat => guard.chat_signal(),
        };
        let count = rows
            .len()
            .clamp(TAB_PICKER.minimum_rows, TAB_PICKER.maximum_rows);
        #[expect(clippy::cast_precision_loss, reason = "at most a few rows")]
        let list = MODEL_PICKER.row_height * count as f32;
        let extent = size(
            TAB_PICKER.width,
            MODEL_PICKER.heading_height + MODEL_PICKER.column_padding * 2.0 + list,
        );
        let weak = session.downgrade();
        let picker = cx.new(|cx| {
            let changes = cx.observe(&changed, |picker: &mut Self, _, cx| {
                picker.refresh(cx);
                cx.notify();
            });
            let typed = cx.weak_entity();
            let search = search_field(
                "tab-picker-search",
                kr_i18n::t!("assistant-search-tabs"),
                move |text, cx| {
                    let picker = typed.clone();
                    cx.defer(move |cx| {
                        drop(picker.update(cx, |picker, cx| picker.search_for(text, cx)));
                    });
                },
                cx,
            );
            Self {
                session: weak,
                field,
                search,
                text: String::new(),
                rows,
                lit: None,
                scroll: UniformListScrollHandle::new(),
                _changes: changes,
            }
        });
        let focus = picker.read(cx).search.focus_handle(cx);
        Some(MenuContent::Panel(MenuPanel {
            view: picker.into(),
            focus,
            extent,
            label: kr_i18n::t!("assistant-add-tabs"),
        }))
    }

    fn refresh(&mut self, cx: &App) {
        if let Some(session) = self.session.upgrade() {
            self.rows = rows(session.read(cx), self.field, &self.text);
            self.lit = self.lit.filter(|row| *row < self.rows.len());
        }
    }

    fn search_for(&mut self, text: String, cx: &mut Context<Self>) {
        if self.text == text {
            return;
        }
        self.text = text;
        self.refresh(cx);
        // Enter takes the best match.
        let found = !self.text.trim().is_empty() && !self.rows.is_empty();
        self.lit = found.then_some(0);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// Adds a tab to the question, or takes it out.
    fn toggle(&self, row: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get(row) {
            let (tab, bring) = (row.tab, !row.brought);
            drop(
                self.session
                    .update(cx, |session, cx| session.bring_page(tab, bring, cx)),
            );
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let composing = self.search.update(cx, |field, cx| {
            field.marked_text_range(window, cx).is_some()
        });
        if composing || event.keystroke.modifiers.modified() {
            return;
        }
        let last = self.rows.len().saturating_sub(1);
        let next = match event.keystroke.key.as_str() {
            "down" => self
                .lit
                .map_or(0, |row| if row < last { row + 1 } else { 0 }),
            "up" => self.lit.and_then(|row| row.checked_sub(1)).unwrap_or(last),
            "enter" => {
                // The menu closes with the key, which this leaves alone.
                if let Some(row) = self.lit.filter(|_| !event.is_held) {
                    self.toggle(row, cx);
                }
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        if next < self.rows.len() {
            self.lit = Some(next);
            self.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    fn hover(&mut self, row: usize, hovered: bool, cx: &mut Context<Self>) {
        let lit = if hovered {
            Some(row)
        } else {
            self.lit.filter(|lit| *lit != row)
        };
        if self.lit != lit {
            self.lit = lit;
            cx.notify();
        }
    }

    fn render_rows(&self, range: Range<usize>, cx: &Context<Self>) -> Vec<AnyElement> {
        range
            .filter_map(|place| Some((place, self.rows.get(place)?)))
            .map(|(place, row)| self.render_row(place, row, cx))
            .collect()
    }

    fn render_row(&self, place: usize, row: &Row, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let id = ("tab-picker-row", row.tab.get()).into();
        let lit = self.lit == Some(place);
        menu_control(id, Role::ListBoxOption, row.title.clone(), lit, cx)
            .aria_selected(row.brought)
            .w_full()
            .h(MODEL_PICKER.row_height)
            .px(MODEL_PICKER.row_padding)
            .flex()
            .items_center()
            .gap(MODEL_PICKER.row_gap)
            .on_hover(cx.listener(move |picker, hovered, _, cx| {
                picker.hover(place, *hovered, cx);
            }))
            .on_click(cx.listener(move |picker, _, _, cx| {
                picker.toggle(place, cx);
                cx.stop_propagation();
            }))
            .child(tab_icon(row.icon.clone(), cx))
            .child(div().flex_1().min_w_0().truncate().child(row.title.clone()))
            .child(
                div()
                    .flex_none()
                    .max_w(TAB_PICKER.site_width)
                    .truncate()
                    .text_size(theme.scale_font(theme.typography.size_small))
                    .text_color(theme.search.description)
                    .child(row.site.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .size(MODEL_PICKER.check_size)
                    .when(row.brought, |mark| {
                        mark.child(
                            IconView::new(Icon::Role(IconRole::Check))
                                .size(MODEL_PICKER.check_size)
                                .color(theme.accent)
                                .surface(IconSurface::Menu),
                        )
                    }),
            )
            .into_any_element()
    }
}

/// A tab's own icon, or a globe.
pub(crate) fn tab_icon(icon: Option<Arc<RenderImage>>, cx: &App) -> AnyElement {
    match icon {
        Some(image) => img(image)
            .flex_none()
            .size(CHAT_BAR.page_icon)
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
        None => IconView::new(Icon::Role(IconRole::Globe))
            .size(CHAT_BAR.page_icon)
            .color(cx.theme().search.text)
            .surface(IconSurface::Menu)
            .into_any_element(),
    }
}

impl Render for TabPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let list = if self.rows.is_empty() {
            let text = kr_i18n::t!("assistant-no-tabs");
            div()
                .id("tab-picker-empty")
                .role(Role::Status)
                .aria_label(text.clone())
                .p(MODEL_PICKER.row_padding)
                .text_color(theme.search.description)
                .child(text)
                .into_any_element()
        } else {
            uniform_list(
                "tab-picker-rows",
                self.rows.len(),
                cx.processor(|picker, range, _, cx| picker.render_rows(range, cx)),
            )
            .track_scroll(&self.scroll)
            .size_full()
            .into_any_element()
        };
        div()
            .id("tab-picker")
            .capture_key_down(cx.listener(Self::on_key))
            // A press on a row leaves the keyboard in the search.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .size_full()
            .flex()
            .flex_col()
            .text_size(theme.scale_font(theme.typography.size))
            .child(search_row(self.search.clone(), true, cx))
            .child(
                div()
                    .id("tab-picker-list")
                    .role(Role::ListBox)
                    .aria_label(kr_i18n::t!("assistant-add-tabs"))
                    .flex_1()
                    .min_h_0()
                    .p(MODEL_PICKER.column_padding)
                    .child(list),
            )
    }
}
