//! The flyout window used as a modal dialog: it covers the whole browser
//! window, dims it, and centres its card (`WorkspaceEditor::TryOpen`).

use std::{rc::Rc, time::Duration};

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, KeyDownEvent, Pixels, Size, Window, div, px,
    size,
};
use kr_ui::{ActiveTheme as _, PopupShadowInsets};

use super::{
    AnchoredCardPopup, FlyoutGeometry, FlyoutWindowController, PopupBackdropRectPx,
    forward_unhandled_root_key,
};
use crate::chrome::content_dialog::DialogLook;
use crate::chrome::hidden_popups;

/// What an open dialog covers.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Cover {
    /// The browser window, which still gets its shortcuts.
    #[default]
    Window,
    /// The browser window, which gets no shortcuts until the dialog closes.
    Modal,
    /// A page, which the browser dims itself.
    Page,
}

/// How long the closing motion takes that a dialog draws itself.
pub(super) type DrawnExit = Rc<dyn Fn(&App) -> Duration>;

impl FlyoutGeometry {
    /// A window over all of `client`. The dialog draws its own card inside.
    #[must_use]
    pub(crate) fn covering(client: Size<Pixels>, scale: f32) -> Self {
        let (width, height) = (f32::from(client.width), f32::from(client.height));
        Self {
            card_width_dip: width,
            card_height_dip: height,
            scrolling: false,
            corner_radius_dip: 0.0,
            border_thickness_dip: 0.0,
            shadow_insets: PopupShadowInsets {
                left_px: 0,
                top_px: 0,
                right_px: 0,
                bottom_px: 0,
                scale_factor: scale,
            },
            show_shadows: false,
            window_width_dip: width,
            window_height_dip: height,
            backdrop_rect_px: PopupBackdropRectPx {
                x_px: 0,
                y_px: 0,
                width_px: 0,
                height_px: 0,
            },
            covers: true,
        }
    }
}

impl AnchoredCardPopup {
    pub(crate) const fn set_cover(&mut self, cover: Cover) {
        self.cover = cover;
    }

    /// Leaves the shade behind the card and all motion to the content. `exit`
    /// tells how long it takes to close, from the moment the window hides.
    pub(crate) fn draw_own_motion(&mut self, exit: DrawnExit) {
        self.drawn_exit = Some(exit);
    }

    /// Starts the dialog's opening motion once its window shows.
    pub(super) fn enter_dialog(&mut self, window: &Window, cx: &App) {
        let drawn = self.drawn_exit.is_some();
        match &mut self.dialog {
            Some(dialog) if drawn => dialog.enter_drawn(window),
            Some(dialog) => dialog.enter(window, cx.theme(), cx),
            None => {}
        }
    }

    /// Starts the dialog's closing motion. Returns false when the window has to
    /// hide at once.
    pub(super) fn leave_dialog(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let theme = cx.theme().clone();
        let view = cx.weak_entity();
        let finish = move |window: &mut Window, cx: &mut App| {
            drop(view.update(cx, |view, _| view.prepare_hidden(window)));
            hidden_popups::hide(window, cx);
        };
        let drawn = self.drawn_exit.as_ref().map(|exit| exit(cx));
        self.dialog.as_mut().is_some_and(|dialog| match drawn {
            Some(duration) => dialog.leave_drawn(duration, window, finish, cx),
            None => dialog.leave(window, &theme, finish, cx),
        })
    }

    fn dialog_leaving(&self) -> bool {
        self.dialog
            .as_ref()
            .is_some_and(crate::chrome::content_dialog::DialogPresence::leaving)
    }

    /// Follows the browser window's size while the dialog is open.
    fn cover(
        &mut self,
        parent: AnyWindowHandle,
        area: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.hidden || self.dialog_leaving() {
            return;
        }
        let Some(placement) = &mut self.placement else {
            return;
        };
        self.geometry = FlyoutGeometry::covering(area.size, window.scale_factor());
        placement.parent = parent;
        placement.anchor_rect = area;
        window.show_anchored_popup(placement, area.size, false);
        cx.notify();
    }

    fn on_dialog_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.keystroke.modifiers;
        let plain = !modifiers.control && !modifiers.alt && !modifiers.platform;
        match event.keystroke.key.as_str() {
            "tab" if plain => {
                if modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                cx.stop_propagation();
            }
            // The focused button clicks when the key comes up.
            "enter" if plain => cx.stop_propagation(),
            _ if self.cover == Cover::Modal => {}
            // An editor receives a character only while its key is unhandled.
            _ => {
                if let Some(session) = self.session.upgrade() {
                    let host = Rc::clone(session.read(cx).host());
                    forward_unhandled_root_key(&*host, event, self.text_input_active, false, cx);
                }
            }
        }
    }

    pub(super) fn render_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let card = (self.builder)(window, cx);
        let theme = cx.theme().clone();
        let drawn = self.drawn_exit.is_some();
        let (opacity, card) = match &mut self.dialog {
            Some(dialog) if !drawn => dialog.render(card, &theme, window, cx),
            _ => (1.0, card),
        };
        div()
            .id("dialog-popup-root")
            .track_focus(&self.surface_focus)
            .when(!self.dialog_leaving(), |root| {
                root.capture_key_down(cx.listener(Self::on_preview_key_down))
                    .on_key_down(cx.listener(Self::on_dialog_key_down))
            })
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .font_family(theme.typography.family.clone())
            .text_size(theme.typography.size)
            .text_color(theme.palette.text)
            .when(!drawn && self.cover != Cover::Page, |root| {
                root.child(DialogLook::new(&theme).smoke(opacity))
            })
            .child(card)
            .into_any_element()
    }
}

impl FlyoutWindowController {
    #[must_use]
    pub(crate) fn is_shown(&self) -> bool {
        self.state.shown.get()
    }

    /// Fits the open dialog's window to `area` in the coordinates of `parent`.
    pub(crate) fn cover(&self, parent: AnyWindowHandle, area: Bounds<Pixels>, cx: &mut App) {
        if !self.is_shown() {
            return;
        }
        if let Some(popup) = self.state.popup.get() {
            drop(popup.update(cx, |view, window, cx| view.cover(parent, area, window, cx)));
        }
    }
}

/// A whole window area as the size of a dialog window.
#[must_use]
pub(crate) fn dialog_extent(width: f32, height: f32) -> Size<Pixels> {
    size(px(width.max(1.0)), px(height.max(1.0)))
}
