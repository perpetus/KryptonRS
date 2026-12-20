//! Site Permissions top-level window view (`browser_tools_window.cpp`).

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    Context, Entity, FocusHandle, KeyDownEvent, Render, SharedString, UniformListScrollHandle,
    WeakEntity, Window, div, px, uniform_list,
};
use kr_core::{
    core::ids::PermissionId,
    model::browser_tools::{PermissionKind, PermissionSetting},
    presentation::browser_tools::permissions::PermissionRows,
};
use kr_ui::{
    ActiveTheme as _, Icon, IconView, TextInput, TextInputVariant,
    tokens::{
        menus::{APP_MENU, MENU},
        settings::BROWSER_TOOLS,
    },
};

use crate::{Browser, ShellSession};

use super::icons::permission_icon_role;

struct CachedPermissionRow {
    id: PermissionId,
    origin: SharedString,
    label: SharedString,
    description: SharedString,
    kind: PermissionKind,
    setting: PermissionSetting,
    editable: bool,
    choices: Vec<PermissionSetting>,
}

/// Owned Site Permissions window view backed by a virtualized `uniform_list`.
pub(super) struct SitePermissionsView {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    focus: FocusHandle,
    search: Entity<TextInput>,
    scroll: UniformListScrollHandle,
    perm_rows: PermissionRows,
    rows: Vec<CachedPermissionRow>,
    open_dropdown: Option<PermissionId>,
    origin: SharedString,
    can_reset: bool,
    error: SharedString,
    last_search: String,
}

impl SitePermissionsView {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        allow_close: Rc<Cell<bool>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        crate::chrome::text_menu::install(window, session.clone(), cx);
        let focus = cx.focus_handle();
        let placeholder = kr_i18n::t!("browser-tools-search-permissions");
        let search_session = session.clone();
        let search = cx.new(|cx| {
            let mut input = TextInput::new("site-permissions-search", placeholder.clone(), cx);
            input.set_variant(TextInputVariant::Search { attached: false }, cx);
            input.set_placeholder(placeholder, cx);
            input.on_change(move |text, _, cx| {
                let Some(entity) = search_session.upgrade() else {
                    return;
                };
                let owned = text.to_owned();
                cx.defer(move |cx| {
                    entity.update(cx, |session, cx| {
                        session.set_permission_search(owned, cx);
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
                        session.dismiss_site_permissions(cx);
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
            perm_rows: PermissionRows::default(),
            rows: Vec::new(),
            open_dropdown: None,
            origin: SharedString::default(),
            can_reset: false,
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
            let perms = guard.store().permissions();
            self.perm_rows.rebuild(perms);
            self.origin = SharedString::from(perms.origin.clone());
            self.can_reset = PermissionRows::can_reset(perms);
            self.error = SharedString::from(perms.error.clone());
            self.rows.clear();
            for row in self.perm_rows.rows(perms) {
                self.rows.push(CachedPermissionRow {
                    id: row.id,
                    origin: SharedString::from(row.origin.to_owned()),
                    label: SharedString::from(row.label.to_owned()),
                    description: SharedString::from(row.description.to_owned()),
                    kind: row.kind,
                    setting: row.setting,
                    editable: row.editable,
                    choices: row.choices().to_vec(),
                });
            }
            if self.last_search == perms.search {
                None
            } else {
                self.last_search = perms.search.clone();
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
                session.dismiss_site_permissions(cx);
            });
        });
    }

    fn set_permission(
        &mut self,
        id: PermissionId,
        setting: PermissionSetting,
        cx: &mut Context<Self>,
    ) {
        self.open_dropdown = None;
        let browser = Rc::clone(&self.browser);
        let session = self.session.clone();
        cx.defer(move |cx| {
            if let Err(error) = browser.set_site_permission(id, setting, cx)
                && let Some(entity) = session.upgrade()
            {
                entity.update(cx, |session, cx| {
                    session.set_permission_error(error.message.clone(), cx);
                });
            }
        });
        cx.notify();
    }

    fn reset_permissions(&self, cx: &mut Context<Self>) {
        if self.origin.is_empty() {
            return;
        }
        let origin = self.origin.to_string();
        let browser = Rc::clone(&self.browser);
        let session = self.session.clone();
        cx.defer(move |cx| {
            if let Err(error) = browser.reset_site_permissions(&origin, cx)
                && let Some(entity) = session.upgrade()
            {
                entity.update(cx, |session, cx| {
                    session.set_permission_error(error.message.clone(), cx);
                });
            }
        });
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            if self.open_dropdown.take().is_some() {
                cx.notify();
            } else {
                self.dismiss(cx);
            }
            cx.stop_propagation();
        }
    }
}

impl Render for SitePermissionsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let bg = theme.palette.window_background;
        let surface = theme.palette.overlay;
        let border = theme.palette.overlay_border;
        let text = theme.palette.text;
        let muted = theme.palette.text_muted;
        let icon_color = theme.palette.icon;
        let pill = theme.palette.pill;
        let pill_hover = theme.palette.pill_hover;
        let selected_bg = theme.palette.selection;
        let font_family = theme.typography.family.clone();
        let title_size = theme.scale_font(BROWSER_TOOLS.title_size);
        let size_body = theme.scale_font(theme.typography.size);
        let size_small = theme.scale_font(theme.typography.size_small);

        let heading = kr_i18n::t!("browser-tools-site-permissions");
        let empty_text = kr_i18n::t!("browser-tools-no-matching-permissions");
        let reset_label = kr_i18n::t!("browser-tools-reset-permissions");
        let row_count = self.rows.len();
        let status_text = kr_i18n::t!("browser-tools-permission-status", count = row_count);
        let show_reset = !self.origin.is_empty();
        let can_reset = self.can_reset;
        let list_view = cx.entity();

        div()
            .id("site-permissions-root")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .p(BROWSER_TOOLS.padding)
            .bg(bg)
            .text_color(text)
            .font_family(font_family)
            .flex()
            .flex_col()
            .gap(BROWSER_TOOLS.gap)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(title_size)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(heading),
                    )
                    .when(!self.origin.is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(size_small)
                                .text_color(muted)
                                .child(self.origin.clone()),
                        )
                    }),
            )
            .child(self.search.clone())
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h(px(0.0))
                    .w_full()
                    .rounded(cx.theme().resolve_radius(MENU.radius))
                    .border(MENU.border_width)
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
                                    "site-permissions-list",
                                    row_count,
                                    move |range, _window, cx| {
                                        let this = list_view.read(cx);
                                        range
                                            .filter_map(|idx| this.rows.get(idx))
                                            .map(|row| {
                                                let id = row.id;
                                                let is_open = this.open_dropdown == Some(id);
                                                let editable = row.editable;
                                                let setting = row.setting;
                                                let choices = row.choices.clone();
                                                let name = format!("{}, {}", row.label, row.origin);
                                                let toggle_view = list_view.clone();

                                                div()
                                                    .id(("permission-row", id.get()))
                                                    .role(gpui::Role::Row)
                                                    .aria_label(name.clone())
                                                    .relative()
                                                    .w_full()
                                                    .h(BROWSER_TOOLS.permission_row_height)
                                                    .px(APP_MENU.row_padding_inline)
                                                    .flex()
                                                    .items_center()
                                                    .gap(BROWSER_TOOLS.gap)
                                                    .child(
                                                        div()
                                                            .w(BROWSER_TOOLS.permission_icon_width)
                                                            .flex_shrink_0()
                                                            .flex()
                                                            .items_center()
                                                            .justify_center()
                                                            .child(
                                                                IconView::new(Icon::Role(
                                                                    permission_icon_role(row.kind),
                                                                ))
                                                                .size(
                                                                    BROWSER_TOOLS.prompt_icon_size,
                                                                )
                                                                .color(icon_color),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w(px(0.0))
                                                            .flex()
                                                            .flex_col()
                                                            .child(
                                                                div()
                                                                    .truncate()
                                                                    .text_size(size_body)
                                                                    .text_color(text)
                                                                    .child(row.label.clone()),
                                                            )
                                                            .child(
                                                                div()
                                                                    .truncate()
                                                                    .text_size(size_small)
                                                                    .text_color(muted)
                                                                    .child(row.origin.clone()),
                                                            )
                                                            .when(!row.description.is_empty(), |el| {
                                                                el.child(
                                                                    div()
                                                                        .truncate()
                                                                        .text_size(size_small)
                                                                        .text_color(muted)
                                                                        .child(row.description.clone()),
                                                                )
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .relative()
                                                            .w(BROWSER_TOOLS.permission_choice_width)
                                                            .flex_shrink_0()
                                                            .child(
                                                                div()
                                                                    .id(("permission-choice", id.get()))
                                                                    .role(gpui::Role::ComboBox)
                                                                    .aria_label(name)
                                                                    .w_full()
                                                                    .px(BROWSER_TOOLS.gap)
                                                                    .py(APP_MENU.row_padding_block)
                                                                    .rounded(cx.theme().resolve_radius(MENU.radius))
                                                                    .border(MENU.border_width)
                                                                    .border_color(border)
                                                                    .bg(pill)
                                                                    .when(editable, |btn| {
                                                                        btn.cursor_pointer()
                                                                            .hover(move |s| s.bg(pill_hover))
                                                                            .on_click(move |_, _, cx| {
                                                                                toggle_view.update(
                                                                                    cx,
                                                                                    |view, cx| {
                                                                                        view.open_dropdown =
                                                                                            if view.open_dropdown == Some(id) {
                                                                                                None
                                                                                            } else {
                                                                                                Some(id)
                                                                                            };
                                                                                        cx.notify();
                                                                                    },
                                                                                );
                                                                            })
                                                                    })
                                                                    .when(!editable, |btn| btn.opacity(0.45))
                                                                    .text_size(size_small)
                                                                    .child(setting_text(setting)),
                                                            )
                                                            .when(is_open, |el| {
                                                                el.child(
                                                                    div()
                                                                        .id(("permission-dropdown", id.get()))
                                                                        .role(gpui::Role::ListBox)
                                                                        .absolute()
                                                                        .top_full()
                                                                        .left_0()
                                                                        .right_0()
                                                                        .mt(px(4.0))
                                                                        .p(MENU.padding)
                                                                        .rounded(cx.theme().resolve_radius(MENU.radius))
                                                                        .border(MENU.border_width)
                                                                        .border_color(border)
                                                                        .bg(surface)
                                                                        .flex()
                                                                        .flex_col()
                                                                        .children(choices.into_iter().enumerate().map(
                                                                            |(idx, choice)| {
                                                                                let active = choice == setting;
                                                                                let select_view = list_view.clone();
                                                                                div()
                                                                                    .id((
                                                                                        "permission-option",
                                                                                        id.get() * 8 + idx as u64,
                                                                                    ))
                                                                                    .role(gpui::Role::ListBoxOption)
                                                                                    .aria_selected(active)
                                                                                    .px(APP_MENU.row_padding_inline)
                                                                                    .py(APP_MENU.row_padding_block)
                                                                                    .rounded(cx.theme().resolve_radius(MENU.radius))
                                                                                    .when(active, |opt| opt.bg(selected_bg))
                                                                                    .hover(move |s| s.bg(pill_hover))
                                                                                    .cursor_pointer()
                                                                                    .text_size(size_small)
                                                                                    .on_click(move |_, _, cx| {
                                                                                        select_view.update(
                                                                                            cx,
                                                                                            |view, cx| {
                                                                                                view.set_permission(id, choice, cx);
                                                                                            },
                                                                                        );
                                                                                    })
                                                                                    .child(setting_text(choice))
                                                                            },
                                                                        )),
                                                                )
                                                            }),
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
                        .py(APP_MENU.row_padding_block)
                        .rounded(cx.theme().resolve_radius(MENU.radius))
                        .border(MENU.border_width)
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
                    .child(div().text_size(size_small).text_color(muted).child(status_text))
                    .when(show_reset, |el| {
                        el.child(
                            div()
                                .id("permissions-reset-button")
                                .role(gpui::Role::Button)
                                .aria_label(reset_label.clone())
                                .px(BROWSER_TOOLS.gap)
                                .py(APP_MENU.row_padding_block)
                                .rounded(cx.theme().resolve_radius(MENU.radius))
                                .border(MENU.border_width)
                                .border_color(border)
                                .bg(pill)
                                .when(can_reset, |btn| {
                                    btn.cursor_pointer()
                                        .hover(move |s| s.bg(pill_hover))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.reset_permissions(cx);
                                        }))
                                })
                                .when(!can_reset, |btn| btn.opacity(0.45))
                                .text_size(size_body)
                                .child(reset_label),
                        )
                    }),
            )
    }
}

fn setting_text(setting: PermissionSetting) -> SharedString {
    match setting {
        PermissionSetting::Default => kr_i18n::t!("browser-tools-use-default"),
        PermissionSetting::Allow => kr_i18n::t!("browser-tools-allow"),
        PermissionSetting::Block => kr_i18n::t!("browser-tools-block"),
        PermissionSetting::Ask => kr_i18n::t!("browser-tools-ask"),
        PermissionSetting::Session => kr_i18n::t!("browser-tools-allow-for-session"),
    }
}
