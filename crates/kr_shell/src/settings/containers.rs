//! Settings Containers page: primary profile's container catalog, CRUD editor,
//! drag-and-drop and keyboard reordering, and default-marker visibility toggle
//! (`settings_containers.cpp:1-448`).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Entity, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Role, SharedString, Window, div, px,
};
use kr_core::{
    core::{color::Color, ids::ProfileId},
    model::{
        appearance::{AppearanceEdit, AppearanceFlag},
        containers::{Container, ContainerIcon},
    },
    presentation::settings::pages::{SettingsPanel, settings_accent_uses_dark_text},
};
use kr_ui::{
    ActiveTheme as _, Icon, IconRole, IconView, SettingsCard, SettingsSectionView, TextInput,
    tokens::{settings::SETTINGS, workspace::CONTAINERS},
};

use crate::chrome::backdrop::core_color_to_rgba;

use super::{appearance_options::toggle_row, general::AppearanceEditHandler, style::SettingsStyle};

const CONTAINER_COLORS: [(u32, &str); 8] = [
    (0xFF37_ADFF, "containers-container-blue"),
    (0xFF00_C79A, "containers-container-turquoise"),
    (0xFF51_CD00, "containers-container-green"),
    (0xFFFF_CB00, "containers-container-yellow"),
    (0xFFFF_9F00, "containers-container-orange"),
    (0xFFFF_613D, "containers-container-red"),
    (0xFFFF_4BDA, "containers-container-pink"),
    (0xFFAF_51F5, "containers-container-purple"),
];

const CONTAINER_ICONS: [(ContainerIcon, &str); 11] = [
    (ContainerIcon::Personal, "containers-container-personal"),
    (ContainerIcon::Work, "containers-container-work"),
    (ContainerIcon::Shopping, "containers-container-shopping"),
    (ContainerIcon::Social, "containers-container-social"),
    (ContainerIcon::Events, "containers-container-events"),
    (ContainerIcon::Banking, "containers-container-banking"),
    (ContainerIcon::Star, "containers-container-star"),
    (ContainerIcon::Travel, "containers-container-travel"),
    (ContainerIcon::School, "containers-container-school"),
    (ContainerIcon::Private, "containers-container-private"),
    (ContainerIcon::Messaging, "containers-container-messaging"),
];

const fn icon_role(icon: ContainerIcon) -> IconRole {
    match icon {
        ContainerIcon::Personal => IconRole::Person,
        ContainerIcon::Work => IconRole::Apps,
        ContainerIcon::Shopping => IconRole::Bookmark,
        ContainerIcon::Social => IconRole::Share,
        ContainerIcon::Events => IconRole::History,
        ContainerIcon::Banking => IconRole::Shield,
        ContainerIcon::Star => IconRole::Star,
        ContainerIcon::Travel => IconRole::Globe,
        ContainerIcon::School => IconRole::BookOpen,
        ContainerIcon::Private => IconRole::Incognito,
        ContainerIcon::Messaging => IconRole::Chat,
    }
}

const fn icon_label_key(icon: ContainerIcon) -> &'static str {
    match icon {
        ContainerIcon::Personal => "containers-container-personal",
        ContainerIcon::Work => "containers-container-work",
        ContainerIcon::Shopping => "containers-container-shopping",
        ContainerIcon::Social => "containers-container-social",
        ContainerIcon::Events => "containers-container-events",
        ContainerIcon::Banking => "containers-container-banking",
        ContainerIcon::Star => "containers-container-star",
        ContainerIcon::Travel => "containers-container-travel",
        ContainerIcon::School => "containers-container-school",
        ContainerIcon::Private => "containers-container-private",
        ContainerIcon::Messaging => "containers-container-messaging",
    }
}

fn rgba_to_core_color(argb: u32) -> Color {
    let a = ((argb >> 24) & 0xFF) as u8;
    let r = ((argb >> 16) & 0xFF) as u8;
    let g = ((argb >> 8) & 0xFF) as u8;
    let b = (argb & 0xFF) as u8;
    Color::from_argb(a, r, g, b)
}

/// Active container create/edit/delete modal draft owned by `SettingsView`.
#[derive(Clone, Debug)]
pub(crate) struct ContainerDialogDraft {
    pub profile: ProfileId,
    pub id: String,
    pub icon: ContainerIcon,
    pub color: Color,
    pub remove: bool,
    pub error: bool,
}

/// Interactive drag + dialog state owned by `SettingsView`.
#[derive(Default)]
pub(crate) struct ContainersUiState {
    pub dialog: Option<ContainerDialogDraft>,
    pub dragging_id: Option<String>,
    pub drop_index: Option<usize>,
    pub drag_origin_y: f32,
}

impl ContainersUiState {
    pub(crate) fn cancel_drag(&mut self) {
        self.dragging_id = None;
        self.drop_index = None;
    }

    pub(crate) fn close_dialog(&mut self) {
        self.dialog = None;
    }
}

pub(crate) type ContainerOpenEditorHandler =
    Rc<dyn Fn(ProfileId, Option<Container>, bool, &mut Window, &mut App)>;
pub(crate) type ContainerMoveHandler =
    Rc<dyn Fn(ProfileId, Container, usize, &mut Window, &mut App)>;
pub(crate) type ContainerDragStartHandler = Rc<dyn Fn(String, usize, f32, &mut Window, &mut App)>;
pub(crate) type ContainerDragHoverHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;
pub(crate) type ContainerDragDropHandler = Rc<dyn Fn(ProfileId, &mut Window, &mut App)>;
pub(crate) type ContainerUnitHandler = Rc<dyn Fn(&mut Window, &mut App)>;
pub(crate) type ContainerColorHandler = Rc<dyn Fn(Color, &mut Window, &mut App)>;
pub(crate) type ContainerIconHandler = Rc<dyn Fn(ContainerIcon, &mut Window, &mut App)>;

/// Callbacks for the Containers Settings page.
#[derive(Clone)]
pub(crate) struct ContainerCallbacks {
    pub on_appearance_edit: AppearanceEditHandler,
    pub on_open_editor: ContainerOpenEditorHandler,
    pub on_move: ContainerMoveHandler,
    pub on_drag_start: ContainerDragStartHandler,
    pub on_drag_hover: ContainerDragHoverHandler,
    pub on_drag_drop: ContainerDragDropHandler,
    pub on_drag_cancel: ContainerUnitHandler,
}

/// Callbacks for the container create/edit/delete modal dialog.
#[derive(Clone)]
pub(crate) struct ContainerDialogCallbacks {
    pub name_input: Entity<TextInput>,
    pub on_select_color: ContainerColorHandler,
    pub on_select_icon: ContainerIconHandler,
    pub on_submit: ContainerUnitHandler,
    pub on_cancel: ContainerUnitHandler,
}

/// Renders the Containers Settings page.
pub(crate) fn render_containers(
    panel: &SettingsPanel<'_>,
    ui: &ContainersUiState,
    can_edit: bool,
    style: SettingsStyle,
    cb: &ContainerCallbacks,
    cx: &App,
) -> Vec<AnyElement> {
    let theme = cx.theme();
    let hover_bg = theme.palette.button_hover;
    let body_size = theme.scale_font(SETTINGS.body_size);
    let desc_size = theme.scale_font(SETTINGS.description_size);
    let mut sections: Vec<AnyElement> = Vec::new();

    let Some(containers) = panel.containers else {
        return sections;
    };
    let Some(profile) = containers.primary_profile else {
        return sections;
    };
    let Some(catalog) = containers.catalog(profile).filter(|c| c.available) else {
        return sections;
    };

    let entries = &catalog.entries;
    let len = entries.len();
    let add_label = kr_i18n::t!("containers-container-add");
    let edit_label = kr_i18n::t!("containers-container-edit");
    let delete_label = kr_i18n::t!("containers-container-delete");
    let move_up_label = kr_i18n::t!("containers-container-move-up");
    let move_down_label = kr_i18n::t!("containers-container-move-down");

    let mut rows: Vec<AnyElement> = Vec::with_capacity(len);
    for (idx, entry) in entries.iter().enumerate() {
        let is_dragging = ui.dragging_id.as_deref() == Some(entry.id.as_str());
        let show_drop_before = ui.dragging_id.is_some() && ui.drop_index == Some(idx);
        let swatch_ink = if style.high_contrast {
            style.foreground
        } else if settings_accent_uses_dark_text(entry.color) {
            CONTAINERS.dark_swatch_ink
        } else {
            CONTAINERS.light_swatch_ink
        };
        let swatch_bg = if style.high_contrast {
            style.surface
        } else {
            core_color_to_rgba(entry.color)
        };
        let swatch = div()
            .flex_none()
            .size(CONTAINERS.swatch_size)
            .rounded(cx.theme().resolve_radius(CONTAINERS.swatch_radius))
            .bg(swatch_bg)
            .when(style.high_contrast, |el| {
                el.border(SETTINGS.border_width).border_color(style.border)
            })
            .flex()
            .items_center()
            .justify_center()
            .child(
                IconView::new(Icon::Role(icon_role(entry.icon)))
                    .size(CONTAINERS.glyph_size)
                    .color(swatch_ink),
            );

        let drag_id = entry.id.clone();
        let on_drag_start = Rc::clone(&cb.on_drag_start);
        let drag_handle = div()
            .id(SharedString::from(format!("container-drag-{}", entry.id)))
            .flex_none()
            .w(px(20.0))
            .h(CONTAINERS.swatch_size)
            .flex()
            .items_center()
            .justify_center()
            .text_color(style.secondary)
            .when(can_edit, |el| {
                el.cursor_grab().on_mouse_down(
                    MouseButton::Left,
                    move |event: &MouseDownEvent, window, cx| {
                        on_drag_start(
                            drag_id.clone(),
                            idx,
                            f32::from(event.position.y),
                            window,
                            cx,
                        );
                    },
                )
            })
            .child(
                IconView::new(Icon::Role(IconRole::LayoutRows))
                    .size(px(12.0))
                    .color(style.secondary),
            );

        let entry_edit = entry.clone();
        let on_edit = Rc::clone(&cb.on_open_editor);
        let edit_btn = div()
            .id(SharedString::from(format!("container-edit-{}", entry.id)))
            .role(Role::Button)
            .aria_label(edit_label.clone())
            .flex_none()
            .size(SETTINGS.button_min_height)
            .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
            .flex()
            .items_center()
            .justify_center()
            .when(!can_edit, |el| el.opacity(0.45))
            .when(can_edit, |el| {
                el.cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .active(|s| s.opacity(0.86))
                    .on_click(move |_: &ClickEvent, window, cx| {
                        on_edit(profile, Some(entry_edit.clone()), false, window, cx);
                    })
            })
            .child(
                IconView::new(Icon::Role(IconRole::Edit))
                    .size(CONTAINERS.glyph_size)
                    .color(style.foreground),
            );

        let entry_del = entry.clone();
        let on_del = Rc::clone(&cb.on_open_editor);
        let delete_btn = div()
            .id(SharedString::from(format!("container-delete-{}", entry.id)))
            .role(Role::Button)
            .aria_label(delete_label.clone())
            .flex_none()
            .size(SETTINGS.button_min_height)
            .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
            .flex()
            .items_center()
            .justify_center()
            .when(!can_edit, |el| el.opacity(0.45))
            .when(can_edit, |el| {
                el.cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .active(|s| s.opacity(0.86))
                    .on_click(move |_: &ClickEvent, window, cx| {
                        on_del(profile, Some(entry_del.clone()), true, window, cx);
                    })
            })
            .child(
                IconView::new(Icon::Role(IconRole::Delete))
                    .size(CONTAINERS.glyph_size)
                    .color(style.foreground),
            );

        let entry_up = entry.clone();
        let on_up = Rc::clone(&cb.on_move);
        let entry_down = entry.clone();
        let on_down = Rc::clone(&cb.on_move);
        let entry_key = entry.clone();
        let on_key_move = Rc::clone(&cb.on_move);
        let on_hover_row = Rc::clone(&cb.on_drag_hover);
        let dragging_active = ui.dragging_id.is_some();

        let row = div()
            .id(SharedString::from(format!("container-row-{}", entry.id)))
            .w_full()
            .relative()
            .px(SETTINGS.row_inset)
            .py(SETTINGS.row_padding)
            .flex()
            .flex_row()
            .items_center()
            .gap(CONTAINERS.row_gap)
            .when(is_dragging, |el| el.opacity(0.5))
            .when(show_drop_before, |el| {
                el.child(
                    div()
                        .absolute()
                        .top_0()
                        .left(SETTINGS.row_inset)
                        .right(SETTINGS.row_inset)
                        .h(px(2.0))
                        .bg(style.accent),
                )
            })
            .when(dragging_active, |el| {
                el.on_mouse_move(move |_: &MouseMoveEvent, window, cx| {
                    on_hover_row(idx, window, cx);
                })
            })
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if !can_edit || !event.keystroke.modifiers.alt {
                    return;
                }
                if event.keystroke.key == "up" && idx > 0 {
                    cx.stop_propagation();
                    on_key_move(profile, entry_key.clone(), idx - 1, window, cx);
                } else if event.keystroke.key == "down" && idx + 1 < len {
                    cx.stop_propagation();
                    on_key_move(profile, entry_key.clone(), idx + 1, window, cx);
                }
            })
            .child(drag_handle)
            .child(swatch)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .overflow_hidden()
                            .text_ellipsis()
                            .text_size(body_size)
                            .text_color(style.foreground)
                            .child(SharedString::from(entry.name.clone())),
                    )
                    .child(
                        div()
                            .text_size(desc_size)
                            .text_color(style.secondary)
                            .child(kr_i18n::text(icon_label_key(entry.icon))),
                    ),
            )
            .when(can_edit && idx > 0, |el| {
                el.child(
                    div()
                        .id(SharedString::from(format!("container-up-{}", entry.id)))
                        .role(Role::Button)
                        .aria_label(move_up_label.clone())
                        .flex_none()
                        .size(px(28.0))
                        .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(move |_: &ClickEvent, window, cx| {
                            on_up(profile, entry_up.clone(), idx - 1, window, cx);
                        })
                        .child(
                            IconView::new(Icon::Role(IconRole::ArrowUp))
                                .size(px(12.0))
                                .color(style.secondary),
                        ),
                )
            })
            .when(can_edit && idx + 1 < len, |el| {
                el.child(
                    div()
                        .id(SharedString::from(format!("container-down-{}", entry.id)))
                        .role(Role::Button)
                        .aria_label(move_down_label.clone())
                        .flex_none()
                        .size(px(28.0))
                        .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .flex()
                        .items_center()
                        .justify_center()
                        .on_click(move |_: &ClickEvent, window, cx| {
                            on_down(profile, entry_down.clone(), idx + 1, window, cx);
                        })
                        .child(
                            IconView::new(Icon::Role(IconRole::ArrowDown))
                                .size(px(12.0))
                                .color(style.secondary),
                        ),
                )
            })
            .child(edit_btn)
            .child(delete_btn);

        rows.push(row.into_any_element());
    }

    let on_add = Rc::clone(&cb.on_open_editor);
    let add_row = div()
        .w_full()
        .px(SETTINGS.row_inset)
        .py(SETTINGS.row_padding)
        .child(
            div()
                .id("containers-add-btn")
                .role(Role::Button)
                .aria_label(add_label.clone())
                .min_h(SETTINGS.button_min_height)
                .px(SETTINGS.button_padding_inline)
                .py(SETTINGS.button_padding_block)
                .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
                .border(SETTINGS.border_width)
                .border_color(style.border)
                .bg(style.surface)
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(desc_size)
                .text_color(style.foreground)
                .when(!can_edit, |el| el.opacity(0.45))
                .when(can_edit, |el| {
                    el.cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .active(|s| s.opacity(0.86))
                        .on_click(move |_: &ClickEvent, window, cx| {
                            on_add(profile, None, false, window, cx);
                        })
                })
                .child(add_label),
        );
    rows.push(add_row.into_any_element());

    let on_drop = Rc::clone(&cb.on_drag_drop);
    let on_cancel = Rc::clone(&cb.on_drag_cancel);
    let list_card = div()
        .w_full()
        .when(ui.dragging_id.is_some(), |el| {
            el.on_mouse_up(MouseButton::Left, move |_: &MouseUpEvent, window, cx| {
                on_drop(profile, window, cx);
            })
            .on_mouse_up_out(
                MouseButton::Left,
                move |_: &MouseUpEvent, window, cx| {
                    on_cancel(window, cx);
                },
            )
        })
        .child(SettingsCard::new(style.surface, style.border).rows(rows));

    sections.push(
        SettingsSectionView::new(kr_i18n::t!("settings-containers"), style.foreground)
            .child(list_card)
            .into_any_element(),
    );

    // Default container markers toggle
    let show_markers = !panel
        .appearance
        .flags
        .has(AppearanceFlag::HideDefaultContainerMarkers);
    let on_marker_edit = Rc::clone(&cb.on_appearance_edit);
    let marker_row = toggle_row(
        "containers-default-markers",
        "containers-container-default-markers",
        None,
        show_markers,
        panel.state.appearance_editable,
        px(0.0),
        style,
        move |on, window, cx| {
            on_marker_edit(AppearanceEdit::ShowDefaultContainerMarkers(on), window, cx);
        },
    );
    sections.push(
        SettingsCard::new(style.surface, style.border)
            .rows(vec![marker_row])
            .into_any_element(),
    );

    sections
}

/// Renders the create / edit / delete modal dialog (`settings_containers.cpp:322-440`).
pub(crate) fn render_container_dialog(
    draft: &ContainerDialogDraft,
    style: SettingsStyle,
    cb: &ContainerDialogCallbacks,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let hover_bg = theme.palette.button_hover;
    let desc_size = theme.scale_font(SETTINGS.description_size);
    let heading_size = theme.scale_font(SETTINGS.heading_size);
    let title = if draft.remove {
        kr_i18n::t!("containers-container-delete")
    } else if draft.id.is_empty() {
        kr_i18n::t!("containers-container-add")
    } else {
        kr_i18n::t!("containers-container-edit")
    };
    let primary_label = if draft.remove {
        kr_i18n::t!("containers-container-delete")
    } else {
        kr_i18n::t!("workspace-save")
    };
    let cancel_label = kr_i18n::t!("workspace-cancel");

    let mut form = div().w_full().flex().flex_col().gap(CONTAINERS.row_gap);

    if draft.remove {
        form = form.child(
            div()
                .text_size(theme.scale_font(SETTINGS.body_size))
                .text_color(style.secondary)
                .child(kr_i18n::t!("containers-container-delete-help")),
        );
    } else {
        form = form.child(
            div()
                .flex()
                .flex_col()
                .gap(SETTINGS.label_gap)
                .child(
                    div()
                        .text_size(desc_size)
                        .text_color(style.foreground)
                        .child(kr_i18n::t!("containers-container-name")),
                )
                .child(
                    div()
                        .w_full()
                        .min_h(SETTINGS.button_min_height)
                        .px(px(8.0))
                        .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
                        .border(SETTINGS.border_width)
                        .border_color(style.border)
                        .bg(style.surface)
                        .flex()
                        .items_center()
                        .child(cb.name_input.clone()),
                ),
        );

        let color_items: Vec<AnyElement> = CONTAINER_COLORS
            .into_iter()
            .map(|(argb, key)| {
                let color = rgba_to_core_color(argb);
                let selected = draft.color == color;
                let on_pick = Rc::clone(&cb.on_select_color);
                div()
                    .id(SharedString::from(format!("container-color-{argb:08x}")))
                    .role(Role::RadioButton)
                    .aria_label(kr_i18n::text(key))
                    .size(px(36.0))
                    .rounded(cx.theme().resolve_radius(CONTAINERS.swatch_radius))
                    .border(if selected {
                        px(2.0)
                    } else {
                        SETTINGS.border_width
                    })
                    .border_color(if selected { style.accent } else { style.border })
                    .bg(core_color_to_rgba(color))
                    .cursor_pointer()
                    .on_click(move |_: &ClickEvent, window, cx| {
                        on_pick(color, window, cx);
                    })
                    .into_any_element()
            })
            .collect();

        form = form.child(
            div()
                .flex()
                .flex_col()
                .gap(SETTINGS.label_gap)
                .child(
                    div()
                        .text_size(desc_size)
                        .text_color(style.foreground)
                        .child(kr_i18n::t!("containers-container-color")),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(CONTAINERS.row_gap)
                        .children(color_items),
                ),
        );

        let icon_items: Vec<AnyElement> = CONTAINER_ICONS
            .into_iter()
            .map(|(icon, key)| {
                let selected = draft.icon == icon;
                let on_pick = Rc::clone(&cb.on_select_icon);
                div()
                    .id(SharedString::from(format!(
                        "container-icon-{}",
                        icon as u32
                    )))
                    .role(Role::RadioButton)
                    .aria_label(kr_i18n::text(key))
                    .size(px(36.0))
                    .rounded(cx.theme().resolve_radius(CONTAINERS.swatch_radius))
                    .border(if selected {
                        px(2.0)
                    } else {
                        SETTINGS.border_width
                    })
                    .border_color(if selected { style.accent } else { style.border })
                    .bg(style.surface)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover_bg))
                    .on_click(move |_: &ClickEvent, window, cx| {
                        on_pick(icon, window, cx);
                    })
                    .child(
                        IconView::new(Icon::Role(icon_role(icon)))
                            .size(CONTAINERS.glyph_size)
                            .color(style.foreground),
                    )
                    .into_any_element()
            })
            .collect();

        form = form.child(
            div()
                .flex()
                .flex_col()
                .gap(SETTINGS.label_gap)
                .child(
                    div()
                        .text_size(desc_size)
                        .text_color(style.foreground)
                        .child(kr_i18n::t!("containers-container-icon")),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(CONTAINERS.row_gap)
                        .children(icon_items),
                ),
        );
    }

    if draft.error {
        form = form.child(
            div()
                .text_size(desc_size)
                .text_color(kr_ui::color::argb(0xFFCC_3333))
                .child(kr_i18n::t!("containers-container-error")),
        );
    }

    let on_submit = Rc::clone(&cb.on_submit);
    let on_cancel = Rc::clone(&cb.on_cancel);
    div()
        .id("container-dialog-overlay")
        .absolute()
        .inset_0()
        .bg(kr_ui::color::argb(0x8800_0000))
        .flex()
        .items_center()
        .justify_center()
        .p(SETTINGS.page_padding)
        .child(
            div()
                .id("container-dialog")
                .role(Role::Dialog)
                .w_full()
                .max_w(px(460.0))
                .p(px(20.0))
                .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
                .border(SETTINGS.border_width)
                .border_color(style.border)
                .bg(style.surface)
                .flex()
                .flex_col()
                .gap(SETTINGS.row_gap)
                .child(
                    div()
                        .text_size(heading_size)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(style.foreground)
                        .child(title),
                )
                .child(form)
                .child(
                    div()
                        .pt(px(8.0))
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(SETTINGS.row_gap)
                        .child(
                            div()
                                .id("container-dialog-cancel")
                                .role(Role::Button)
                                .aria_label(cancel_label.clone())
                                .min_h(SETTINGS.button_min_height)
                                .px(SETTINGS.button_padding_inline)
                                .py(SETTINGS.button_padding_block)
                                .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
                                .border(SETTINGS.border_width)
                                .border_color(style.border)
                                .bg(style.surface)
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover_bg))
                                .active(|s| s.opacity(0.86))
                                .flex()
                                .items_center()
                                .text_size(desc_size)
                                .text_color(style.foreground)
                                .on_click(move |_: &ClickEvent, window, cx| {
                                    on_cancel(window, cx);
                                })
                                .child(cancel_label),
                        )
                        .child(
                            div()
                                .id("container-dialog-submit")
                                .role(Role::Button)
                                .aria_label(primary_label.clone())
                                .min_h(SETTINGS.button_min_height)
                                .px(SETTINGS.button_padding_inline)
                                .py(SETTINGS.button_padding_block)
                                .rounded(cx.theme().resolve_radius(SETTINGS.card_radius))
                                .bg(style.accent)
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.92))
                                .active(|s| s.opacity(0.86))
                                .flex()
                                .items_center()
                                .text_size(desc_size)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(style.accent_ink)
                                .on_click(move |_: &ClickEvent, window, cx| {
                                    on_submit(window, cx);
                                })
                                .child(primary_label),
                        ),
                ),
        )
        .into_any_element()
}
