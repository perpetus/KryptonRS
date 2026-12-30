//! Task Manager top-level window view (`browser_tools_window.cpp`).

use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui::prelude::*;
use gpui::{
    Context, Entity, FocusHandle, ImageSource, KeyDownEvent, Render, RenderImage, SharedString,
    UniformListScrollHandle, WeakEntity, Window, div, img, px, uniform_list,
};
use kr_core::{
    core::ids::TaskId,
    model::browser_tools::{TaskCategory, TaskColumn, TaskFilter},
    presentation::browser_tools::tasks::{
        ByteAmount, ScaledUnit, TASK_COLUMNS, TASK_FILTERS, TaskRows,
    },
};
use kr_ui::{
    ActiveTheme as _, ControlPaint, Icon, IconView, PaintedControl as _, TextInput,
    TextInputVariant,
    tokens::{menus::APP_MENU, settings::BROWSER_TOOLS},
};

use crate::{
    Browser, ShellSession,
    chrome::window_frame::{WindowFrame, framed, title_bar},
    settings::style::uncovered_fill,
};

use super::icons::task_icon_role;

struct CachedTaskRow {
    id: TaskId,
    title: SharedString,
    profile: SharedString,
    memory_amount: ByteAmount,
    cpu_percent: Option<f64>,
    network_amount: ByteAmount,
    process_id: u32,
    category: TaskCategory,
    icon: Option<Arc<RenderImage>>,
    selected: bool,
}

/// Owned Task Manager window view backed by a virtualized `uniform_list`.
pub(super) struct TaskManagerView {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    focus: FocusHandle,
    search: Entity<TextInput>,
    scroll: UniformListScrollHandle,
    task_rows: TaskRows,
    rows: Vec<CachedTaskRow>,
    filter: TaskFilter,
    sort: (TaskColumn, bool),
    filter_menu_open: bool,
    visible_count: usize,
    total_count: usize,
    common_profile: Option<SharedString>,
    can_end: bool,
    error: SharedString,
    last_search: String,
}

impl TaskManagerView {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        allow_close: Rc<Cell<bool>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        crate::chrome::text_menu::install(window, session.clone(), cx);
        let focus = cx.focus_handle();
        let placeholder = kr_i18n::t!("browser-tools-search-tasks");
        let search_session = session.clone();
        let search = cx.new(|cx| {
            let mut input = TextInput::new("task-manager-search", placeholder.clone(), cx);
            input.set_variant(TextInputVariant::Search { attached: false }, cx);
            input.set_placeholder(placeholder, cx);
            input.on_change(move |text, _, cx| {
                let Some(entity) = search_session.upgrade() else {
                    return;
                };
                let owned = text.to_owned();
                cx.defer(move |cx| {
                    entity.update(cx, |session, cx| {
                        session.set_task_search(owned, cx);
                    });
                });
            });
            input
        });

        let close_session = session.clone();
        window.on_window_should_close(cx, move |_, cx| {
            if allow_close.get() {
                return true;
            }
            if let Some(entity) = close_session.upgrade() {
                cx.defer(move |cx| {
                    entity.update(cx, |session, cx| {
                        session.dismiss_task_manager(cx);
                    });
                });
            }
            false
        });

        let mut this = Self {
            session,
            browser,
            focus,
            search,
            scroll: UniformListScrollHandle::new(),
            task_rows: TaskRows::default(),
            rows: Vec::new(),
            filter: TaskFilter::default(),
            sort: (TaskColumn::Name, true),
            filter_menu_open: false,
            visible_count: 0,
            total_count: 0,
            common_profile: None,
            can_end: false,
            error: SharedString::default(),
            last_search: String::new(),
        };
        this.sync_from_session(cx);
        this
    }

    pub(super) fn prepare_hidden(cx: &mut Context<Self>) {
        // Deliberately do NOT close dropdown popups from an inactive hide path
        // (AGENTS.md "Hidden windows and stale popups").
        cx.notify();
    }

    pub(super) fn sync_from_session(&mut self, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            self.rows.clear();
            return;
        };
        let search_to_sync = {
            let guard = session_entity.read(cx);
            let store = guard.store();
            let tasks = store.tasks();
            self.task_rows.rebuild(tasks);
            let status = self.task_rows.status(tasks);
            self.visible_count = status.visible;
            self.total_count = status.total;
            self.common_profile = status.profile.map(|p| SharedString::from(p.to_owned()));
            self.filter = tasks.filter();
            self.sort = tasks.sort_order();
            self.can_end = tasks.can_end_selection();
            self.error = SharedString::from(tasks.error.clone());
            self.rows.clear();
            for row in self.task_rows.rows(tasks) {
                self.rows.push(CachedTaskRow {
                    id: row.id,
                    title: SharedString::from(row.title.to_owned()),
                    profile: SharedString::from(row.profile.to_owned()),
                    memory_amount: row.memory,
                    cpu_percent: row.cpu_percent,
                    network_amount: row.network,
                    process_id: row.process_id,
                    category: row.category,
                    icon: row.icon.and_then(|id| guard.resolve_image(id)),
                    selected: row.selected,
                });
            }
            if self.last_search == tasks.search() {
                None
            } else {
                self.last_search = tasks.search().to_owned();
                Some(self.last_search.clone())
            }
        };
        if let Some(value) = search_to_sync {
            self.search.update(cx, |input, cx| {
                input.set_value(value, cx);
            });
        }
        cx.notify();
    }

    fn dismiss(&self, cx: &mut Context<Self>) {
        let Some(entity) = self.session.upgrade() else {
            return;
        };
        cx.defer(move |cx| {
            entity.update(cx, |session, cx| {
                session.dismiss_task_manager(cx);
            });
        });
    }

    fn select_filter(&mut self, filter: TaskFilter, cx: &mut Context<Self>) {
        self.filter_menu_open = false;
        let Some(entity) = self.session.upgrade() else {
            return;
        };
        cx.defer(move |cx| {
            entity.update(cx, |session, cx| {
                session.set_task_filter(filter, cx);
            });
        });
        cx.notify();
    }

    fn sort_by(&self, column: TaskColumn, cx: &mut Context<Self>) {
        let Some(entity) = self.session.upgrade() else {
            return;
        };
        cx.defer(move |cx| {
            entity.update(cx, |session, cx| {
                session.sort_tasks(column, cx);
            });
        });
    }

    fn toggle_select(&self, id: TaskId, multi: bool, cx: &mut Context<Self>) {
        let Some(entity) = self.session.upgrade() else {
            return;
        };
        cx.defer(move |cx| {
            entity.update(cx, |session, cx| {
                let mut selected: Vec<TaskId> = if multi {
                    session.store().tasks().selected().to_vec()
                } else {
                    Vec::new()
                };
                if let Some(pos) = selected.iter().position(|&item| item == id) {
                    selected.remove(pos);
                } else {
                    selected.push(id);
                }
                session.select_tasks(&selected, cx);
            });
        });
    }

    fn activate(&self, id: TaskId, cx: &mut Context<Self>) {
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            browser.activate_task(id, cx);
        });
    }

    fn end_selected(&self, cx: &mut Context<Self>) {
        let Some(entity) = self.session.upgrade() else {
            return;
        };
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            let ids = entity.read(cx).store().tasks().selected().to_vec();
            if ids.is_empty() {
                return;
            }
            if let Err(error) = browser.end_tasks(&ids, cx) {
                entity.update(cx, |session, cx| {
                    session.set_task_error(error.message.clone(), cx);
                });
            }
        });
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            if self.filter_menu_open {
                self.filter_menu_open = false;
                cx.notify();
            } else {
                self.dismiss(cx);
            }
            cx.stop_propagation();
        }
    }
}

impl Render for TaskManagerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let frame = WindowFrame::titled(window, theme);
        let bg = uncovered_fill(
            theme,
            theme.system.high_contrast,
            theme.palette.window_background,
        );
        let surface = theme.palette.overlay;
        let border = theme.palette.overlay_border;
        let text = theme.palette.text;
        let muted = theme.palette.text_muted;
        let icon_color = theme.palette.icon;
        let pill_hover = theme.palette.pill_hover;
        let button = theme.button_paint_or(ControlPaint::krypton(
            theme.palette.pill,
            pill_hover,
            border,
        ));
        let menu_radius = theme.sizes.menu.radius;
        let button_radius = theme.corner(|corners| corners.button, menu_radius);
        let item_radius = theme.corner(|corners| corners.menu_item, menu_radius);
        let card_radius = theme.corner(|corners| corners.card, menu_radius);
        let selected_bg = theme.palette.selection;
        let font_family = theme.typography.family.clone();
        let title_size = theme.scale_font(BROWSER_TOOLS.title_size);
        let size_body = theme.scale_font(theme.typography.size);
        let size_small = theme.scale_font(theme.typography.size_small);

        let heading = kr_i18n::t!("browser-tools-task-manager");
        let empty_text = kr_i18n::t!("browser-tools-no-matching-tasks");
        let end_label = kr_i18n::t!("browser-tools-end-process");
        let filter_label = filter_text(self.filter);
        let status_text = if let Some(profile) = self.common_profile.as_ref() {
            kr_i18n::t!(
                "browser-tools-task-status-with-profile",
                visible = self.visible_count,
                total = self.total_count,
                profile = profile.as_ref()
            )
        } else {
            kr_i18n::t!(
                "browser-tools-task-status",
                visible = self.visible_count,
                total = self.total_count
            )
        };
        let row_count = self.rows.len();
        let can_end = self.can_end;
        let (sort_col, sort_asc) = self.sort;
        let list_view = cx.entity();
        let row_inline = cx.theme().sizes.app_menu.row_padding_inline;

        let close = self.session.clone();
        let content = div()
            .id("task-manager-root")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .relative()
            .size_full()
            .p(BROWSER_TOOLS.padding)
            .pt(BROWSER_TOOLS.padding.max(frame.strip))
            .when_some(bg, Styled::bg)
            .text_color(text)
            .font_family(font_family)
            .flex()
            .flex_col()
            .gap(BROWSER_TOOLS.gap)
            .child(
                div()
                    .text_size(title_size)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(heading),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(BROWSER_TOOLS.gap)
                    .child(div().flex_1().min_w(px(0.0)).child(self.search.clone()))
                    .child(
                        div()
                            .id("task-filter-button")
                            .role(gpui::Role::ComboBox)
                            .aria_label(kr_i18n::t!("browser-tools-task-category"))
                            .px(BROWSER_TOOLS.gap)
                            .py(theme.sizes.app_menu.row_padding_block)
                            .rounded(button_radius)
                            .border(theme.sizes.menu.border_width)
                            .painted(button)
                            .cursor_pointer()
                            .text_size(size_body)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.filter_menu_open = !this.filter_menu_open;
                                cx.notify();
                            }))
                            .child(filter_label),
                    )
                    .when(self.filter_menu_open, |el| {
                        el.child(
                            div()
                                .id("task-filter-dropdown")
                                .role(gpui::Role::ListBox)
                                .absolute()
                                .top_full()
                                .right_0()
                                .mt(px(4.0))
                                .p(theme.sizes.menu.padding)
                                .rounded(cx.theme().resolve_radius(theme.sizes.menu.radius))
                                .border(theme.sizes.menu.border_width)
                                .border_color(border)
                                .bg(surface)
                                .flex()
                                .flex_col()
                                .children(TASK_FILTERS.into_iter().enumerate().map(
                                    |(idx, filter)| {
                                        let active = filter == self.filter;
                                        div()
                                            .id(("task-filter-option", idx))
                                            .role(gpui::Role::ListBoxOption)
                                            .aria_selected(active)
                                            .px(theme.sizes.app_menu.row_padding_inline)
                                            .py(theme.sizes.app_menu.row_padding_block)
                                            .rounded(item_radius)
                                            .when(active, |row| row.bg(selected_bg))
                                            .hover(move |s| s.bg(pill_hover))
                                            .cursor_pointer()
                                            .text_size(size_body)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.select_filter(filter, cx);
                                            }))
                                            .child(filter_text(filter))
                                    },
                                )),
                        )
                    }),
            )
            .child(
                div()
                    .w_full()
                    .px(theme.sizes.app_menu.row_padding_inline)
                    .flex()
                    .items_center()
                    .gap(BROWSER_TOOLS.gap)
                    .children(TASK_COLUMNS.into_iter().enumerate().map(|(idx, column)| {
                        let mut label = column_text(column).to_string();
                        if column == sort_col {
                            label.push_str(if sort_asc { " \u{2191}" } else { " \u{2193}" });
                        }
                        let btn = div()
                            .id(("task-sort-col", idx))
                            .role(gpui::Role::Button)
                            .aria_label(column_text(column))
                            .px(px(6.0))
                            .py(theme.sizes.app_menu.row_padding_block)
                            .rounded(button_radius)
                            .hover(move |s| s.bg(pill_hover))
                            .cursor_pointer()
                            .text_size(size_small)
                            .text_color(muted)
                            .flex()
                            .items_center()
                            .when(column != TaskColumn::Name, Styled::justify_end)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.sort_by(column, cx);
                            }))
                            .child(label);
                        match column {
                            TaskColumn::Name => btn.flex_1().min_w(BROWSER_TOOLS.name_min_width),
                            TaskColumn::Memory => btn.w(BROWSER_TOOLS.memory_width).flex_shrink_0(),
                            TaskColumn::Cpu => btn.w(BROWSER_TOOLS.cpu_width).flex_shrink_0(),
                            TaskColumn::Network => {
                                btn.w(BROWSER_TOOLS.network_width).flex_shrink_0()
                            }
                            TaskColumn::Process => {
                                btn.w(BROWSER_TOOLS.process_width).flex_shrink_0()
                            }
                        }
                    })),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .rounded(card_radius)
                    .border(theme.sizes.menu.border_width)
                    .border_color(border)
                    .overflow_hidden()
                    .map(|container| {
                        if row_count == 0 {
                            container.flex().items_center().justify_center().child(
                                div()
                                    .text_size(size_body)
                                    .text_color(muted)
                                    .child(empty_text),
                            )
                        } else {
                            container.child(
                                uniform_list(
                                    "task-manager-list",
                                    row_count,
                                    move |range, _window, cx| {
                                        let this = list_view.read(cx);
                                        range
                                            .filter_map(|idx| this.rows.get(idx))
                                            .map(|row| {
                                                let id = row.id;
                                                let memory = format_bytes(row.memory_amount);
                                                let network = format_rate(row.network_amount);
                                                let cpu = match row.cpu_percent {
                                                    Some(value) => {
                                                        let formatted = format!("{value:.1}");
                                                        kr_i18n::t!(
                                                            "browser-tools-cpu-percent",
                                                            amount = formatted
                                                        )
                                                    }
                                                    None => {
                                                        kr_i18n::t!("browser-tools-cpu-unavailable")
                                                    }
                                                };
                                                let pid = row.process_id.to_string();
                                                let row_bg = if row.selected {
                                                    selected_bg
                                                } else {
                                                    gpui::transparent_black().into()
                                                };
                                                let click_view = list_view.clone();
                                                let icon_view = match row.icon.clone() {
                                                    Some(image) => img(ImageSource::Render(image))
                                                        .w(APP_MENU.icon_size)
                                                        .h(APP_MENU.icon_size)
                                                        .flex_shrink_0()
                                                        .into_any_element(),
                                                    None => IconView::new(Icon::Role(
                                                        task_icon_role(row.category),
                                                    ))
                                                    .size(APP_MENU.icon_size)
                                                    .color(icon_color)
                                                    .into_any_element(),
                                                };
                                                div()
                                                    .id(("task-row", id.get()))
                                                    .role(gpui::Role::Row)
                                                    .aria_selected(row.selected)
                                                    .aria_label(format!(
                                                        "{}, {}",
                                                        row.title, row.profile
                                                    ))
                                                    .w_full()
                                                    .h(BROWSER_TOOLS.row_height)
                                                    .px(row_inline)
                                                    .flex()
                                                    .items_center()
                                                    .gap(BROWSER_TOOLS.gap)
                                                    .bg(row_bg)
                                                    .hover(move |s| s.bg(pill_hover))
                                                    .cursor_pointer()
                                                    .text_size(size_small)
                                                    .on_click(
                                                        move |event: &gpui::ClickEvent, _, cx| {
                                                            let count = event.click_count();
                                                            let multi = event.modifiers().control
                                                                || event.modifiers().shift;
                                                            click_view.update(cx, |view, cx| {
                                                                if count >= 2 {
                                                                    view.activate(id, cx);
                                                                } else {
                                                                    view.toggle_select(
                                                                        id, multi, cx,
                                                                    );
                                                                }
                                                            });
                                                        },
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w(BROWSER_TOOLS.name_min_width)
                                                            .flex()
                                                            .items_center()
                                                            .gap(BROWSER_TOOLS.gap)
                                                            .child(icon_view)
                                                            .child(
                                                                div()
                                                                    .flex_1()
                                                                    .min_w(px(0.0))
                                                                    .truncate()
                                                                    .child(row.title.clone()),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .w(BROWSER_TOOLS.memory_width)
                                                            .flex_shrink_0()
                                                            .text_right()
                                                            .child(memory),
                                                    )
                                                    .child(
                                                        div()
                                                            .w(BROWSER_TOOLS.cpu_width)
                                                            .flex_shrink_0()
                                                            .text_right()
                                                            .child(cpu),
                                                    )
                                                    .child(
                                                        div()
                                                            .w(BROWSER_TOOLS.network_width)
                                                            .flex_shrink_0()
                                                            .text_right()
                                                            .child(network),
                                                    )
                                                    .child(
                                                        div()
                                                            .w(BROWSER_TOOLS.process_width)
                                                            .flex_shrink_0()
                                                            .text_right()
                                                            .child(pid),
                                                    )
                                            })
                                            .collect::<Vec<_>>()
                                    },
                                )
                                .size_full()
                                .track_scroll(&self.scroll),
                            )
                        }
                    }),
            )
            .when(!self.error.is_empty(), |el| {
                el.child(
                    div()
                        .w_full()
                        .px(BROWSER_TOOLS.gap)
                        .py(theme.sizes.app_menu.row_padding_block)
                        .rounded(card_radius)
                        .border(theme.sizes.menu.border_width)
                        .border_color(border)
                        .bg(surface)
                        .text_size(size_small)
                        .child(self.error.clone()),
                )
            })
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(BROWSER_TOOLS.gap)
                    .child(
                        div()
                            .text_size(size_small)
                            .text_color(muted)
                            .child(status_text),
                    )
                    .child(
                        div()
                            .id("task-end-button")
                            .role(gpui::Role::Button)
                            .aria_label(end_label.clone())
                            .px(BROWSER_TOOLS.gap)
                            .py(theme.sizes.app_menu.row_padding_block)
                            .rounded(button_radius)
                            .border(theme.sizes.menu.border_width)
                            .border_color(button.border)
                            .bg(button.rest)
                            .when(can_end, |btn| {
                                btn.cursor_pointer()
                                    .hover(move |s| button.hovered(s))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.end_selected(cx);
                                    }))
                            })
                            .when(!can_end, |btn| btn.opacity(0.45))
                            .text_size(size_body)
                            .child(end_label),
                    ),
            )
            .children(title_bar(frame, text, move |_, cx| {
                if let Some(session) = close.upgrade() {
                    cx.defer(move |cx| {
                        session.update(cx, ShellSession::dismiss_task_manager);
                    });
                }
            }))
            .into_any_element();
        framed(frame, content, window, cx.theme())
    }
}

fn filter_text(filter: TaskFilter) -> SharedString {
    match filter {
        TaskFilter::TabsAndExtensions => kr_i18n::t!("browser-tools-filter-tabs-and-extensions"),
        TaskFilter::Browser => kr_i18n::t!("browser-tools-filter-browser"),
        TaskFilter::All => kr_i18n::t!("browser-tools-filter-all"),
    }
}

fn column_text(column: TaskColumn) -> SharedString {
    match column {
        TaskColumn::Name => kr_i18n::t!("browser-tools-column-name"),
        TaskColumn::Memory => kr_i18n::t!("browser-tools-column-memory"),
        TaskColumn::Cpu => kr_i18n::t!("browser-tools-column-cpu"),
        TaskColumn::Network => kr_i18n::t!("browser-tools-column-network"),
        TaskColumn::Process => kr_i18n::t!("browser-tools-column-process"),
    }
}

fn unit_text(unit: ScaledUnit) -> String {
    match unit {
        ScaledUnit::Kibibyte => kr_i18n::t!("browser-tools-kibibyte"),
        ScaledUnit::Mebibyte => kr_i18n::t!("browser-tools-mebibyte"),
    }
    .to_string()
}

fn format_bytes(amount: ByteAmount) -> String {
    match amount {
        ByteAmount::Bytes(bytes) => {
            let num = bytes.to_string();
            let unit = kr_i18n::t!("browser-tools-byte");
            kr_i18n::t!("browser-tools-size", amount = num, unit = &unit).to_string()
        }
        ByteAmount::Scaled { amount, unit } => {
            let num = format!("{amount:.1}");
            let unit = unit_text(unit);
            kr_i18n::t!("browser-tools-size", amount = num, unit = unit).to_string()
        }
    }
}

fn format_rate(amount: ByteAmount) -> String {
    match amount {
        ByteAmount::Bytes(bytes) => {
            let num = bytes.to_string();
            let unit = kr_i18n::t!("browser-tools-byte");
            kr_i18n::t!("browser-tools-rate", amount = num, unit = &unit).to_string()
        }
        ByteAmount::Scaled { amount, unit } => {
            let num = format!("{amount:.1}");
            let unit = unit_text(unit);
            kr_i18n::t!("browser-tools-rate", amount = num, unit = unit).to_string()
        }
    }
}
