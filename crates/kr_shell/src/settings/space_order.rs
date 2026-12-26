//! Dragging Spaces into a new order on the Spaces page.

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Entity, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, div,
};
use kr_core::core::ids::SpaceId;
use kr_ui::{SettingsCard, SettingsRow, tokens::settings::SETTINGS};

use super::{
    SettingsView,
    reorder::{RowDrag, drag_grip, drop_line},
    style::SettingsStyle,
};

/// Adds dragging to the list of Spaces. Only made when the browser can move them.
#[derive(Clone)]
pub(crate) struct SpaceOrder {
    view: Entity<SettingsView>,
    drag: Option<RowDrag<SpaceId>>,
}

impl SpaceOrder {
    /// Puts the grip in front of a Space's row and shows where a dragged one lands.
    pub(crate) fn row(
        &self,
        index: usize,
        space: SpaceId,
        row: SettingsRow,
        style: SettingsStyle,
    ) -> AnyElement {
        let start = self.view.clone();
        let hover = self.view.clone();
        let drag = self.drag;
        let grip = drag_grip(("settings-drag-space", space.get()), style)
            .ml(SETTINGS.row_inset)
            // The row keeps its own inset. Without this the name would sit too far away.
            .mr(SETTINGS.row_inset * -0.5)
            .cursor_grab()
            .on_mouse_down(MouseButton::Left, move |_: &MouseDownEvent, _, cx| {
                start.update(cx, |view, cx| view.start_space_drag(space, index, cx));
            });
        div()
            .relative()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .when(drag.is_some_and(|drag| drag.row == space), |el| {
                el.opacity(0.5)
            })
            .when(drag.is_some(), |el| {
                el.on_mouse_move(move |_: &MouseMoveEvent, _, cx| {
                    hover.update(cx, |view, cx| view.hover_space(index, cx));
                })
            })
            .child(grip)
            .child(div().flex_1().min_w_0().child(row))
            .children(drag.and_then(|drag| drop_line(index, drag.from, drag.to, style)))
            .into_any_element()
    }

    /// Ends the drag on release: inside the list it moves the Space, outside it doesn't.
    pub(crate) fn list(&self, card: SettingsCard) -> AnyElement {
        let drop = self.view.clone();
        let cancel = self.view.clone();
        div()
            .w_full()
            .when(self.drag.is_some(), |el| {
                el.on_mouse_up(MouseButton::Left, move |_: &MouseUpEvent, _, cx| {
                    drop.update(cx, SettingsView::drop_space);
                })
                .on_mouse_up_out(
                    MouseButton::Left,
                    move |_: &MouseUpEvent, _, cx| {
                        cancel.update(cx, |view, cx| {
                            view.cancel_space_drag(cx);
                        });
                    },
                )
            })
            .child(card)
            .into_any_element()
    }
}

impl SettingsView {
    /// The drag support for a list of `count` Spaces, if the browser can move them.
    pub(super) fn space_order(&self, count: usize, view: &Entity<Self>) -> Option<SpaceOrder> {
        (count > 1 && self.browser.library_capabilities().move_spaces).then(|| SpaceOrder {
            view: view.clone(),
            drag: self.space_drag,
        })
    }

    fn start_space_drag(&mut self, space: SpaceId, index: usize, cx: &mut Context<Self>) {
        self.space_drag = Some(RowDrag {
            row: space,
            from: index,
            to: index,
        });
        cx.notify();
    }

    fn hover_space(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(drag) = self.space_drag.as_mut()
            && drag.to != index
        {
            drag.to = index;
            cx.notify();
        }
    }

    fn drop_space(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.space_drag.take() else {
            return;
        };
        if drag.from != drag.to
            && let Some(session) = self.session.upgrade()
        {
            cx.defer(move |cx| {
                session.update(cx, |session, cx| {
                    session.move_space(drag.row, drag.to, cx);
                });
            });
        }
        cx.notify();
    }

    /// Drops the drag without moving anything. Returns whether there was one.
    pub(super) fn cancel_space_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let dragging = self.space_drag.take().is_some();
        if dragging {
            cx.notify();
        }
        dragging
    }
}
