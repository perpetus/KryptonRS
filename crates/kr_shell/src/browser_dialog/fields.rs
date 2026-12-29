//! The rows of a browser dialog.

use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, ObjectFit, Role, SharedString, Window, div, img, px};
use kr_core::model::browser_dialog::{DialogAction, DialogControl, DialogField};
use kr_ui::{
    CheckBox, ComboBox, ComboBoxItem, ControlPaint, FocusStop, PaintedControl as _, Theme,
    tokens::{boost_editor::text_box as header, browser_dialog as tokens, multi_page::dialog},
};

use super::view::{Control, DialogView};
use crate::chrome::text_box::text_box;

const DISABLED_OPACITY: f32 = 0.45;

fn element_id(kind: &str, field: u64) -> SharedString {
    SharedString::from(format!("dialog-{kind}-{field}"))
}

impl DialogView {
    pub(super) fn field(
        &self,
        field: &DialogField,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        match &field.control {
            DialogControl::Paragraph {
                heading,
                text,
                secondary,
            } => div()
                .flex()
                .flex_col()
                .gap(tokens::HEADING_GAP)
                .when(!heading.is_empty(), |paragraph| {
                    paragraph.child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(heading.clone()),
                    )
                })
                .child(
                    div()
                        .when(*secondary, |text| text.text_color(theme.palette.text_muted))
                        .child(self.text(field.id, text, theme, window, cx)),
                )
                .into_any_element(),
            DialogControl::Checkbox { label, checked } => {
                let view = cx.weak_entity();
                let id = field.id;
                let name = if field.accessible_name.is_empty() {
                    &label.text
                } else {
                    &field.accessible_name
                };
                CheckBox::new(
                    element_id("check", id),
                    name.clone(),
                    self.text(id, label, theme, window, cx),
                    *checked,
                )
                .enabled(field.enabled)
                .label_has_links(label.spans.iter().any(|span| span.link))
                .focus_handle(self.handle(Control::Field(id), cx))
                .on_toggle(move |checked, _, cx| {
                    drop(view.update(cx, |view, cx| {
                        view.act(DialogAction::SetChecked { field: id, checked }, cx);
                    }));
                })
                .into_any_element()
            }
            DialogControl::Choice {
                label,
                options,
                selected,
            } => {
                let view = cx.weak_entity();
                let id = field.id;
                let name = if field.accessible_name.is_empty() {
                    label
                } else {
                    &field.accessible_name
                };
                let items = options
                    .iter()
                    .map(|option| ComboBoxItem::option(option.clone()))
                    .collect();
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(header::HEADER_GAP)
                    .when(!label.is_empty(), |choice| {
                        choice.child(div().child(label.clone()))
                    })
                    .child(
                        ComboBox::new(element_id("choice", id), name.clone(), items)
                            .selected(Some(*selected))
                            .enabled(field.enabled)
                            .focus_handle(self.handle(Control::Field(id), cx))
                            .on_select(move |option, _, cx| {
                                drop(view.update(cx, |view, cx| {
                                    view.act(DialogAction::Select { field: id, option }, cx);
                                }));
                            }),
                    )
                    .into_any_element()
            }
            DialogControl::Text { label, .. } => self.input(field.id).map_or_else(
                || div().into_any_element(),
                |input| {
                    let label = (!label.is_empty()).then(|| SharedString::from(label.clone()));
                    text_box(input, label, None, theme)
                },
            ),
            DialogControl::Command { label, .. } => self.command(field, label, theme, cx),
            DialogControl::Separator => div()
                .flex_none()
                .h(px(1.0))
                .w_full()
                .bg(theme.palette.separator)
                .into_any_element(),
        }
    }

    /// A row that acts at once.
    fn command(
        &self,
        field: &DialogField,
        label: &str,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = field.id;
        let name = if field.accessible_name.is_empty() {
            label
        } else {
            &field.accessible_name
        };
        let radius = theme.corner(|corners| corners.row, dialog::ROW_RADIUS);
        let icon = self.image(id).map(|image| {
            img(image)
                .flex_none()
                .size(tokens::COMMAND_ICON_SIZE)
                .object_fit(ObjectFit::Contain)
        });
        let paint = theme.button_paint_or(ControlPaint::krypton(
            gpui::transparent_black().into(),
            theme.palette.button_hover,
            theme.palette.overlay_border,
        ));
        let row = div()
            .id(element_id("command", id))
            .role(Role::Button)
            .aria_label(name.to_owned())
            .aria_disabled(!field.enabled)
            .relative()
            .w_full()
            .min_h(dialog::BUTTON_HEIGHT)
            .px(dialog::CHECK_GAP)
            .flex()
            .items_center()
            .gap(dialog::CHECK_GAP)
            .rounded(radius)
            .border_1()
            .painted(paint)
            .children(icon)
            .child(div().min_w_0().truncate().child(label.to_owned()));
        if !field.enabled {
            return row.opacity(DISABLED_OPACITY).into_any_element();
        }
        let row = row.on_click(cx.listener(move |view, _, _, cx| {
            view.act(DialogAction::Activate { field: id }, cx);
        }));
        FocusStop::new(row, radius)
            .handle(self.handle(Control::Field(id), cx))
            .into_any_element()
    }
}
