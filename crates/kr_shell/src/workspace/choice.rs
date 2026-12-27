//! Sidebar inline creation choice control (`sidebar_creation_choice.hpp`,
//! `sidebar_creation_choice.cpp`).
//!
//! Draws a two-column pill row (`label` + right-aligned choice button) using
//! `SPACE_CREATION` tokens and opens its choice menu in an owned
//! [`AnchoredPopup`] (`MENU` tokens).

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Context, ElementId, IntoElement, Pixels, Render, Rgba, Role,
    SharedString, WeakEntity, Window, canvas, div,
};
use kr_core::core::geometry::Rect;
use kr_ui::{
    ActiveTheme as _, FocusStop, MenuRow,
    tokens::{menus::MenuDensity, workspace::SPACE_CREATION},
};

use crate::{ShellSession, host::ShellHost};

use super::popup::{AnchoredCardPopup, FlyoutGeometry, FlyoutWindowController};

type ChoiceSelectCallback = Rc<dyn Fn(usize, &mut App)>;
type ChoiceCloseCallback = Rc<dyn Fn(&mut App)>;

/// Inline choice row used for Profile and Default Container in
/// `SidebarSpaceCreation`.
pub(crate) struct SidebarCreationChoice {
    id_prefix: SharedString,
    label: SharedString,
    choices: Vec<SharedString>,
    selected_index: Option<usize>,
    enabled: bool,
    field_fill: Rgba,
    button_fill: Rgba,
    button_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    flyout: FlyoutWindowController,
    on_select: Option<ChoiceSelectCallback>,
    on_close: Option<ChoiceCloseCallback>,
}

impl SidebarCreationChoice {
    #[must_use]
    pub(crate) fn new(
        id_prefix: impl Into<SharedString>,
        session: WeakEntity<ShellSession>,
        host: Rc<dyn ShellHost>,
    ) -> Self {
        Self {
            id_prefix: id_prefix.into(),
            label: SharedString::default(),
            choices: Vec::new(),
            selected_index: None,
            enabled: true,
            field_fill: gpui::transparent_black().into(),
            button_fill: gpui::transparent_black().into(),
            button_bounds: Rc::new(Cell::new(None)),
            flyout: FlyoutWindowController::new(session, host),
            on_select: None,
            on_close: None,
        }
    }

    pub(crate) fn set_on_select(&mut self, callback: impl Fn(usize, &mut App) + 'static) {
        self.on_select = Some(Rc::new(callback));
    }

    pub(crate) fn set_on_close(&mut self, callback: impl Fn(&mut App) + 'static) {
        self.on_close = Some(Rc::new(callback));
    }

    #[must_use]
    pub(crate) fn owns_input(&self) -> bool {
        self.flyout.is_open()
    }

    #[must_use]
    pub(crate) const fn selected_index(&self) -> Option<usize> {
        self.selected_index
    }

    pub(crate) fn set_label(&mut self, label: impl Into<SharedString>, cx: &mut Context<Self>) {
        let next = label.into();
        if self.label != next {
            self.label = next;
            cx.notify();
        }
    }

    pub(crate) fn set_fills(&mut self, field: Rgba, button: Rgba, cx: &mut Context<Self>) {
        if self.field_fill != field || self.button_fill != button {
            self.field_fill = field;
            self.button_fill = button;
            cx.notify();
        }
    }

    pub(crate) fn set_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.enabled != enabled {
            self.enabled = enabled;
            cx.notify();
        }
    }

    pub(crate) fn replace(
        &mut self,
        choices: Vec<SharedString>,
        index: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        self.choices = choices;
        self.select(index, cx);
    }

    pub(crate) fn select(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        let bounded = index.filter(|&i| i < self.choices.len());
        if self.selected_index != bounded || !self.choices.is_empty() {
            self.selected_index = bounded;
            cx.notify();
        }
    }

    pub(crate) fn close(&mut self, cx: &mut Context<Self>) {
        let was_open = self.flyout.is_open();
        self.flyout.hide(cx);
        if was_open && let Some(cb) = self.on_close.as_ref() {
            let _ = cb;
        }
        cx.notify();
    }

    pub(crate) fn destroy(&self, cx: &mut App) {
        self.flyout.destroy(cx);
    }

    fn dismiss_from_popup(&mut self, cx: &mut Context<Self>) {
        let was_open = self.flyout.is_open();
        self.flyout.hide(cx);
        if was_open {
            cx.notify();
            if let Some(cb) = self.on_close.clone() {
                cx.defer(move |cx| cb(cx));
            }
        }
    }

    fn open_menu(&self, window: &Window, cx: &mut Context<Self>) {
        if !self.enabled || self.flyout.is_open() || self.choices.is_empty() {
            return;
        }
        let Some(bounds) = self.button_bounds.get() else {
            return;
        };
        let theme = cx.theme().clone();
        let row_count = self.choices.len().max(1);
        let max_label_len = self
            .choices
            .iter()
            .map(|c| c.len())
            .max()
            .unwrap_or(8)
            .clamp(8, 36);
        let est_w = (max_label_len as f32 * 7.2 + 56.0).clamp(140.0, 260.0);
        let row_h = f32::from(theme.menu_metrics_at(MenuDensity::Compact).row_min_height);
        let pad = f32::from(theme.sizes.menu.padding) * 2.0
            + f32::from(theme.sizes.menu.border_width) * 2.0;
        let est_h = (row_count as f32 * row_h + pad).min(360.0);

        let radius = f32::from(theme.resolve_radius(theme.sizes.menu.radius));
        let border_w = f32::from(theme.sizes.menu.border_width);
        let geometry = FlyoutGeometry::compute(est_w, est_h, radius, border_w, window, cx);

        let weak_self = cx.weak_entity();
        let builder: super::popup::FlyoutContentBuilder =
            Rc::new(move |_window, popup_cx: &mut Context<AnchoredCardPopup>| {
                let Some(choice_entity) = weak_self.upgrade() else {
                    return div().into_any_element();
                };
                let (choices, selected, id_prefix) = {
                    let guard = choice_entity.read(popup_cx);
                    (
                        guard.choices.clone(),
                        guard.selected_index,
                        guard.id_prefix.clone(),
                    )
                };
                let weak_pick = weak_self.clone();
                let items: Vec<AnyElement> = choices
                    .into_iter()
                    .enumerate()
                    .map(|(index, label)| {
                        let pick = weak_pick.clone();
                        MenuRow::new(
                            ElementId::Name(format!("{id_prefix}-item-{index}").into()),
                            label,
                        )
                        .toggle(selected == Some(index))
                        .on_click(move |_, _, cx| {
                            let pick_inner = pick.clone();
                            cx.defer(move |cx| {
                                drop(pick_inner.update(cx, |this, cx| {
                                    this.select(Some(index), cx);
                                    if let Some(cb) = this.on_select.clone() {
                                        cx.defer(move |cx| cb(index, cx));
                                    }
                                    this.dismiss_from_popup(cx);
                                }));
                            });
                        })
                        .into_any_element()
                    })
                    .collect();
                div()
                    .id(ElementId::Name(format!("{id_prefix}-menu-body").into()))
                    .size_full()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .p(theme.sizes.menu.padding)
                    .children(items)
                    .into_any_element()
            });

        let weak_dismiss = cx.weak_entity();
        let on_dismiss: super::popup::FlyoutDismissCallback = Rc::new(move |cx| {
            drop(weak_dismiss.update(cx, Self::dismiss_from_popup));
        });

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
            None,
            cx,
        );
        cx.notify();
    }
}

impl Render for SidebarCreationChoice {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let selected_label = self
            .selected_index
            .and_then(|idx| self.choices.get(idx))
            .cloned()
            .unwrap_or_default();

        let bounds_slot = Rc::clone(&self.button_bounds);
        let probe = canvas(
            move |bounds, _, _| {
                bounds_slot.set(Some(bounds));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0();

        let radius = theme.corner(|corners| corners.field, SPACE_CREATION.field_radius);
        let button_radius = theme.corner(
            |corners| corners.button,
            SPACE_CREATION.choice_button_radius,
        );
        let font_size = theme.scale_font(theme.typography.size);
        let hover_bg = theme.palette.tab_hover;
        let text_color = theme.chrome_ink.text;
        let enabled = self.enabled;
        let open = self.flyout.is_open();

        let button = div()
            .id(ElementId::Name(
                format!("{}-choice-button", self.id_prefix).into(),
            ))
            .role(Role::ComboBox)
            .aria_label(self.label.clone())
            .relative()
            .flex_none()
            .min_h(SPACE_CREATION.row_min_height)
            .px(SPACE_CREATION.field_padding_inline)
            .rounded(button_radius)
            .bg(if open { hover_bg } else { self.button_fill })
            .when(enabled, |el| el.hover(move |style| style.bg(hover_bg)))
            .when(!enabled, |el| el.opacity(0.45))
            .flex()
            .items_center()
            .justify_center()
            .font_family(theme.typography.family.clone())
            .text_size(font_size)
            .text_color(text_color)
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_menu(window, cx);
            }))
            .child(probe)
            .child(selected_label);
        let button = if enabled {
            FocusStop::new(button, button_radius).into_any_element()
        } else {
            button.into_any_element()
        };

        div()
            .id(ElementId::Name(format!("{}-choice", self.id_prefix).into()))
            .w_full()
            .rounded(radius)
            .bg(self.field_fill)
            .p(SPACE_CREATION.choice_padding)
            .flex()
            .items_center()
            .justify_between()
            .gap(SPACE_CREATION.choice_padding)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_family(theme.typography.family.clone())
                    .text_size(font_size)
                    .text_color(text_color)
                    .child(self.label.clone()),
            )
            .child(button)
    }
}
