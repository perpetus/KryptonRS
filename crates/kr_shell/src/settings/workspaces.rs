//! Settings Workspaces page: current profile, workspace list with switch,
//! create, edit, and delete controls, inline workspace editor dialog, workspace
//! swipe toggle, and profile action links
//! (`settings_browser.cpp:814-817, 877-884, 939-1145`).

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, ClickEvent, Entity, FontWeight, Role, SharedString, Window, div, px};
use kr_core::{
    core::ids::SpaceId,
    model::{
        browser_settings::{SettingsAction, SettingsControl},
        settings::LayoutEdit,
        space::Space,
        ui_text::settings::SettingsText,
    },
    presentation::settings::{
        layout::{LayoutOption, layout_option_value},
        pages::SettingsPanel,
        text::SettingsLabel,
    },
};
use kr_ui::{
    ActiveTheme as _, SettingsCard, SettingsRow, SettingsSectionView, TextInput,
    tokens::settings::SETTINGS,
};

use super::{
    appearance_options::toggle_row,
    browser_rows,
    general::{LayoutEditHandler, SettingsActionHandler},
    space_order::SpaceOrder,
    style::SettingsStyle,
};

pub(crate) type SpaceSwitchHandler = Rc<dyn Fn(SpaceId, &mut Window, &mut App)>;
pub(crate) type WorkspaceOpenEditorHandler = Rc<dyn Fn(Option<Space>, bool, &mut Window, &mut App)>;
pub(crate) type WorkspaceUnitHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// Active workspace create/edit/delete dialog draft owned by `SettingsView`.
#[derive(Clone, Debug)]
pub(crate) struct WorkspaceDialogDraft {
    pub space: Space,
    pub remove: bool,
    pub name_error: bool,
}

/// Callbacks used by the Workspaces Settings page.
#[derive(Clone)]
pub(crate) struct WorkspacesCallbacks {
    pub on_switch_space: SpaceSwitchHandler,
    pub on_open_editor: WorkspaceOpenEditorHandler,
    pub on_layout_edit: LayoutEditHandler,
    pub on_action: SettingsActionHandler,
    /// Set when the Spaces can be dragged into a new order.
    pub order: Option<SpaceOrder>,
}

/// Callbacks used by the inline workspace editor / delete dialog.
#[derive(Clone)]
pub(crate) struct WorkspaceDialogCallbacks {
    pub name_input: Entity<TextInput>,
    pub glyph_input: Entity<TextInput>,
    pub on_submit: WorkspaceUnitHandler,
    pub on_cancel: WorkspaceUnitHandler,
}

fn small_button(
    id: impl Into<gpui::ElementId>,
    label: SharedString,
    enabled: bool,
    style: SettingsStyle,
    hover_bg: gpui::Rgba,
    font_size: gpui::Pixels,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_none()
        .min_h(SETTINGS.button_min_height)
        .px(SETTINGS.button_padding_inline)
        .py(SETTINGS.button_padding_block)
        .rounded(style.card_radius)
        .border(SETTINGS.border_width)
        .border_color(style.border)
        .bg(style.surface)
        .flex()
        .items_center()
        .justify_center()
        .text_size(font_size)
        .text_color(style.foreground)
        .when(!enabled, |el| el.opacity(0.45))
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .active(|s| s.opacity(0.85))
                .on_click(move |_: &ClickEvent, window, cx| {
                    on_click(window, cx);
                })
        })
        .child(label)
        .into_any_element()
}

/// Renders the Workspaces Settings page.
pub(crate) fn render_workspaces(
    panel: &SettingsPanel<'_>,
    style: SettingsStyle,
    cb: &WorkspacesCallbacks,
    cx: &App,
) -> Vec<AnyElement> {
    let mut sections: Vec<AnyElement> = Vec::new();
    let browser = panel.browser;
    let workspaces = panel.workspaces;
    let spaces = workspaces.spaces();
    let active_space = workspaces.active();
    let switchable = panel.state.capabilities.workspace_switchable;
    let editable = panel.state.capabilities.workspace_editable;
    let hover_bg = cx.theme().palette.button_hover;
    let body_size = cx.theme().scale_font(SETTINGS.body_size);
    let desc_size = cx.theme().scale_font(SETTINGS.description_size);

    // 1. Current profile card
    if browser.supports_control(SettingsControl::Profile)
        && let Some(snapshot) = browser.snapshot()
    {
        let value = div()
            .flex_none()
            .text_size(body_size)
            .text_color(style.foreground)
            .child(SharedString::from(snapshot.profile_name.clone()));
        let row = SettingsRow::new(
            kr_i18n::t!("settings-current-profile"),
            style.foreground,
            style.secondary,
        )
        .description(kr_i18n::t!("settings-workspaces-help"))
        .control(value);
        sections.push(
            SettingsCard::new(style.surface, style.border)
                .row(row)
                .into_any_element(),
        );
    }

    // 2. Workspace list card
    let mut rows: Vec<AnyElement> = spaces
        .iter()
        .enumerate()
        .filter_map(|(idx, space)| {
            let space_id = space.id?;
            let active = active_space == Some(space_id);
            let label = if space.glyph.is_empty() {
                SharedString::from(space.name.clone())
            } else {
                SharedString::from(format!("{}  {}", space.glyph, space.name))
            };
            let mut controls = div().flex().flex_row().gap(SETTINGS.row_gap);
            if switchable {
                let on_switch = Rc::clone(&cb.on_switch_space);
                controls = controls.child(small_button(
                    ("settings-switch-space", space_id.get()),
                    kr_i18n::t!("settings-switch-workspace"),
                    !active,
                    style,
                    hover_bg,
                    desc_size,
                    move |window, cx| on_switch(space_id, window, cx),
                ));
            }
            if editable {
                let space_edit = space.clone();
                let on_edit = Rc::clone(&cb.on_open_editor);
                controls = controls.child(small_button(
                    ("settings-edit-space", space_id.get()),
                    kr_i18n::t!("settings-edit-workspace"),
                    true,
                    style,
                    hover_bg,
                    desc_size,
                    move |window, cx| on_edit(Some(space_edit.clone()), false, window, cx),
                ));
                if space.removable() {
                    let space_del = space.clone();
                    let on_del = Rc::clone(&cb.on_open_editor);
                    controls = controls.child(small_button(
                        ("settings-delete-space", space_id.get()),
                        kr_i18n::t!("settings-delete-workspace"),
                        true,
                        style,
                        hover_bg,
                        desc_size,
                        move |window, cx| on_del(Some(space_del.clone()), true, window, cx),
                    ));
                }
            }
            let row = SettingsRow::new(label, style.foreground, style.secondary)
                .when(active, |r| {
                    r.description(kr_i18n::t!("settings-active-workspace"))
                })
                .control(controls);
            Some(match &cb.order {
                Some(order) => order.row(idx, space_id, row, style),
                None => row.into_any_element(),
            })
        })
        .collect();
    if editable {
        let on_create = Rc::clone(&cb.on_open_editor);
        rows.push(
            div()
                .w_full()
                .px(SETTINGS.row_inset)
                .py(SETTINGS.row_padding)
                .child(small_button(
                    "settings-create-workspace-btn",
                    kr_i18n::t!("settings-create-workspace"),
                    true,
                    style,
                    hover_bg,
                    desc_size,
                    move |window, cx| on_create(None, false, window, cx),
                ))
                .into_any_element(),
        );
    }
    if !rows.is_empty() {
        let card = SettingsCard::new(style.surface, style.border).rows(rows);
        let list = match &cb.order {
            Some(order) => order.list(card),
            None => card.into_any_element(),
        };
        sections.push(
            SettingsSectionView::new(kr_i18n::t!("settings-workspace-list"), style.foreground)
                .child(list)
                .into_any_element(),
        );
    }

    // 3. Workspace swipe toggle
    if panel.state.layout_editable && switchable {
        let on_swipe =
            layout_option_value(panel.layout, LayoutOption::WorkspaceSwipe).unwrap_or(false);
        let on_layout = Rc::clone(&cb.on_layout_edit);
        let row = toggle_row(
            "settings-workspace-swipe",
            "settings-workspace-swipe",
            Some("settings-workspace-swipe-help"),
            on_swipe,
            true,
            px(0.0),
            style,
            move |on, window, cx| on_layout(LayoutEdit::WorkspaceSwipe(on), window, cx),
        );
        sections.push(
            SettingsCard::new(style.surface, style.border)
                .rows(vec![row])
                .into_any_element(),
        );
    }

    // 4. Profile action links
    let action_items = [
        (
            "settings-act-manage-profile",
            SettingsAction::ManageProfile,
            SettingsText::SettingsManageProfile,
        ),
        (
            "settings-act-add-profile",
            SettingsAction::AddProfile,
            SettingsText::SettingsAddProfile,
        ),
        (
            "settings-act-profile-picker",
            SettingsAction::ProfilePicker,
            SettingsText::SettingsProfilePicker,
        ),
    ];
    let mut action_rows: Vec<AnyElement> = Vec::new();
    for (id, action, text) in action_items {
        if !browser.supports_action(action) {
            continue;
        }
        let pending = browser.action.is_some_and(|a| a.value == action);
        let enabled = browser.actionable && browser.action.is_none();
        let on_action = Rc::clone(&cb.on_action);
        action_rows.push(browser_rows::action_row(
            id,
            SettingsLabel::Settings(text),
            Some(SettingsLabel::Settings(
                SettingsText::SettingsOpenBrowserHelp,
            )),
            action,
            enabled,
            pending,
            style,
            move |act, window, cx| on_action(act, window, cx),
            cx,
        ));
    }
    if !action_rows.is_empty() {
        sections.push(
            SettingsCard::new(style.surface, style.border)
                .rows(action_rows)
                .into_any_element(),
        );
    }

    sections
}

/// Renders the inline workspace create / edit / delete modal dialog.
pub(crate) fn render_workspace_dialog(
    draft: &WorkspaceDialogDraft,
    style: SettingsStyle,
    cb: &WorkspaceDialogCallbacks,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let hover_bg = theme.palette.button_hover;
    let desc_size = theme.scale_font(SETTINGS.description_size);
    let heading_size = theme.scale_font(SETTINGS.heading_size);
    let title = if draft.remove {
        kr_i18n::t!("settings-delete-workspace")
    } else if draft.space.id.is_none() {
        kr_i18n::t!("settings-create-workspace")
    } else {
        kr_i18n::t!("settings-edit-workspace")
    };
    let primary_label = if draft.remove {
        kr_i18n::t!("settings-delete-workspace")
    } else {
        kr_i18n::t!("workspace-save")
    };
    let cancel_label = kr_i18n::t!("workspace-cancel");

    let mut form = div().w_full().flex().flex_col().gap(SETTINGS.row_gap);
    if draft.remove {
        form = form.child(
            div()
                .text_size(theme.scale_font(SETTINGS.body_size))
                .text_color(style.secondary)
                .child(kr_i18n::t!("settings-delete-workspace-help")),
        );
    } else {
        form = form
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(SETTINGS.label_gap)
                    .child(
                        div()
                            .text_size(desc_size)
                            .text_color(style.foreground)
                            .child(kr_i18n::t!("settings-workspace-name")),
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
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(SETTINGS.label_gap)
                    .child(
                        div()
                            .text_size(desc_size)
                            .text_color(style.foreground)
                            .child(kr_i18n::t!("settings-workspace-icon")),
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
                            .child(cb.glyph_input.clone()),
                    ),
            );
        if draft.name_error {
            form = form.child(
                div()
                    .text_size(desc_size)
                    .text_color(kr_ui::color::argb(0xFFCC_3333))
                    .child(kr_i18n::t!("workspace-name-required")),
            );
        }
    }

    let on_submit = Rc::clone(&cb.on_submit);
    let on_cancel = Rc::clone(&cb.on_cancel);
    div()
        .id("workspace-dialog-overlay")
        .absolute()
        .inset_0()
        .bg(kr_ui::color::argb(0x8800_0000))
        .flex()
        .items_center()
        .justify_center()
        .p(SETTINGS.page_padding)
        .child(
            div()
                .id("workspace-dialog")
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
                        .child(small_button(
                            "workspace-dialog-cancel",
                            cancel_label,
                            true,
                            style,
                            hover_bg,
                            desc_size,
                            move |window, cx| on_cancel(window, cx),
                        ))
                        .child(
                            div()
                                .id("workspace-dialog-submit")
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
