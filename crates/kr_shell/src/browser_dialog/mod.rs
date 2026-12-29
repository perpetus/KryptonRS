//! The browser's own messages and questions: a card beside a control, or a
//! dialog over the page or the whole window.

mod fields;
mod measure;
mod style;
mod text;
mod view;

use std::{collections::HashMap, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, Bounds, Context, Entity, Pixels, Subscription, WeakEntity, div, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, size,
};
use kr_core::{
    core::{geometry::Rect, ids::DialogId},
    model::browser_dialog::{BrowserDialog, DialogAction, DialogControl, DialogPlacement},
};
use kr_ui::{ActiveTheme as _, tokens::browser_dialog::card};

pub(crate) use style::dialog_style;

use crate::{
    DirtySignal, ShellHost, ShellSession,
    workspace::popup::{
        Cover, FlyoutAfterOpenHook, FlyoutDismissCallback, FlyoutGeometry, FlyoutWindowController,
        dialog_extent,
    },
};
use view::DialogView;

/// The dialog a window shows, and the area it covers or sits beside.
#[derive(Clone, Copy, PartialEq)]
struct Shown {
    dialog: DialogId,
    area: Rect,
    focused: bool,
    focus_requests: u32,
}

struct Surface {
    popup: FlyoutWindowController,
    shown: Option<Shown>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    /// Over the page or the window.
    Cover,
    /// Beside a control.
    Card,
}

pub(crate) struct BrowserDialogHost {
    session: WeakEntity<ShellSession>,
    host: Rc<dyn ShellHost>,
    cover: Surface,
    card: Surface,
    /// One per open dialog, so that one behind another keeps its state.
    views: HashMap<DialogId, Entity<DialogView>>,
    _signal: Subscription,
}

impl BrowserDialogHost {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        host: Rc<dyn ShellHost>,
        signal: &Entity<DirtySignal>,
        cx: &mut Context<Self>,
    ) -> Self {
        let controller = |slot: Slot, cx: &Context<Self>| {
            let weak = cx.weak_entity();
            FlyoutWindowController::new(session.clone(), Rc::clone(&host)).with_failure(Rc::new(
                move |cx| {
                    drop(weak.update(cx, |host, cx| host.give_up(slot, cx)));
                },
            ))
        };
        let cover = controller(Slot::Cover, cx);
        let card = controller(Slot::Card, cx).with_arrow_exit();
        let subscription = cx.observe(signal, |host, _, cx| host.sync(cx));
        Self {
            session,
            host,
            cover: Surface {
                popup: cover,
                shown: None,
            },
            card: Surface {
                popup: card,
                shown: None,
            },
            views: HashMap::new(),
            _signal: subscription,
        }
    }

    pub(crate) fn destroy(&mut self, cx: &mut App) {
        self.views.clear();
        for surface in [&mut self.cover, &mut self.card] {
            surface.shown = None;
            surface.popup.destroy(cx);
        }
    }

    const fn surface(&mut self, slot: Slot) -> &mut Surface {
        match slot {
            Slot::Cover => &mut self.cover,
            Slot::Card => &mut self.card,
        }
    }

    /// The browser shows its own dialog when a window can't open here.
    fn give_up(&mut self, slot: Slot, cx: &mut App) {
        if let Some(shown) = self.surface(slot).shown.take() {
            view::act(&self.session, shown.dialog, DialogAction::Unavailable, cx);
        }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let Some(entity) = self.session.upgrade() else {
            return;
        };
        let session = entity.read(cx);
        let client = session.window_state().client;
        let visible = session.presented() && client.width > 0.0 && client.height > 0.0;
        let dialogs = session.store().dialogs();
        let shown = |dialog: &BrowserDialog| Shown {
            dialog: dialog.id,
            area: match dialog.placement {
                DialogPlacement::Anchored(area) | DialogPlacement::Page(area) => area,
                DialogPlacement::Window => client,
            },
            focused: dialog.takes_focus,
            focus_requests: dialog.focus_requests,
        };
        let cover = dialogs.covering().filter(|_| visible).map(shown);
        let card = dialogs.anchored().filter(|_| visible).map(shown);
        self.views.retain(|id, _| dialogs.find(*id).is_some());
        let updates: Vec<_> = self
            .views
            .iter()
            .filter_map(|(id, view)| Some((view.clone(), dialogs.find(*id)?.clone())))
            .collect();
        for (view, dialog) in updates {
            view.update(cx, |view, cx| view.set_dialog(&dialog, cx));
        }
        self.present(Slot::Cover, cover, cx);
        self.present(Slot::Card, card, cx);
    }

    fn present(&mut self, slot: Slot, next: Option<Shown>, cx: &mut Context<Self>) {
        let surface = self.surface(slot);
        let current = std::mem::replace(&mut surface.shown, next);
        if current.map(|shown| shown.dialog) != next.map(|shown| shown.dialog) {
            if current.is_some() {
                surface.popup.hide(cx);
            }
            if next.is_some() {
                self.request_place(slot, cx);
            }
            return;
        }
        let (Some(current), Some(next)) = (current, next) else {
            return;
        };
        if current.area != next.area {
            self.request_place(slot, cx);
        }
        // The browser gives the keyboard back to a dialog that is still open.
        if next.focused
            && next.focus_requests != current.focus_requests
            && surface_shown(self.surface(slot))
            && let Some(view) = self.views.get(&next.dialog)
        {
            view.update(cx, DialogView::request_focus);
        }
    }

    fn request_place(&self, slot: Slot, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        self.host.with_popup_anchor(
            Box::new(move |parent, cx| {
                drop(weak.update(cx, |host, cx| host.place(slot, parent, cx)));
            }),
            cx,
        );
    }

    /// Opens the slot's window for its dialog, or moves the open one.
    fn place(&mut self, slot: Slot, parent: AnyWindowHandle, cx: &mut Context<Self>) {
        let Some(shown) = self.surface(slot).shown else {
            return;
        };
        let Some(entity) = self.session.upgrade() else {
            return;
        };
        let session = entity.read(cx);
        let Some(dialog) = session.store().dialogs().find(shown.dialog).cloned() else {
            return;
        };
        let client = session.window_state().client;
        let rtl = session.store().window().right_to_left;
        let fallback =
            session.parent_offset_in_frame(parent.window_id(), &session.layout(), client);
        let origin = self
            .host
            .popup_parent_origin(parent, cx)
            .unwrap_or(fallback);
        let area = Bounds::new(
            point(px(shown.area.x - origin.0), px(shown.area.y - origin.1)),
            match slot {
                Slot::Cover => dialog_extent(shown.area.width, shown.area.height),
                Slot::Card => size(px(shown.area.width), px(shown.area.height)),
            },
        );
        let popup = &self.surface(slot).popup;
        if popup.is_shown() {
            match slot {
                Slot::Cover => popup.cover(parent, area, cx),
                Slot::Card => popup.move_to(parent, area, cx),
            }
            return;
        }
        let geometry = match slot {
            Slot::Cover => parent.update(cx, |_, window, _| {
                FlyoutGeometry::covering(area.size, window.scale_factor())
            }),
            Slot::Card => card_geometry(&dialog, client, parent, cx),
        };
        let geometry = match geometry {
            Ok(geometry) => geometry,
            Err(error) => {
                log::warn!("dialogs: the window for a dialog is gone: {error:#}");
                self.give_up(slot, cx);
                return;
            }
        };
        let placement = match slot {
            Slot::Cover => PopupOptions {
                parent,
                anchor_rect: area,
                anchor: PopupAnchor::TopLeft,
                gravity: PopupGravity::BottomRight,
                constraint_adjustment: PopupConstraintAdjustment::empty(),
                offset: point(px(0.0), px(0.0)),
                grab: true,
            },
            Slot::Card => geometry.popup_options(parent, rect(area), rtl),
        };
        let view = self.view(&dialog, slot, cx);
        let after_open = after_open(self.session.clone(), &dialog, &view);
        let dismiss = dismissal(self.session.clone(), &dialog);
        let popup = &self.surface(slot).popup;
        popup.set_passive(!dialog.takes_focus);
        popup.open_placed(
            placement,
            rtl,
            geometry,
            Rc::new(move |_, _| match slot {
                Slot::Cover => view.clone().into_any_element(),
                Slot::Card => div().w_full().child(view.clone()).into_any_element(),
            }),
            dismiss,
            Some(after_open),
            None,
            cx,
        );
    }

    fn view(
        &mut self,
        dialog: &BrowserDialog,
        slot: Slot,
        cx: &mut Context<Self>,
    ) -> Entity<DialogView> {
        let session = self.session.clone();
        let host = cx.weak_entity();
        self.views
            .entry(dialog.id)
            .or_insert_with(|| {
                let id = dialog.id;
                let dialog = dialog.clone();
                cx.new(|cx| {
                    let mut view = DialogView::new(session, dialog, cx);
                    if slot == Slot::Card {
                        view.on_height(Rc::new(move |height, cx| {
                            drop(host.update(cx, |host, cx| host.resize_card(id, height, cx)));
                        }));
                    }
                    view
                })
            })
            .clone()
    }

    /// Fits the card to its content, once that has been laid out.
    fn resize_card(&self, dialog: DialogId, height: f32, cx: &mut App) {
        if self.card.shown.is_some_and(|shown| shown.dialog == dialog) {
            self.card.popup.resize_card(height, cx);
        }
    }
}

fn surface_shown(surface: &Surface) -> bool {
    surface.popup.is_shown()
}

fn rect(bounds: Bounds<Pixels>) -> Rect {
    Rect {
        x: bounds.origin.x.into(),
        y: bounds.origin.y.into(),
        width: bounds.size.width.into(),
        height: bounds.size.height.into(),
    }
}

fn card_geometry(
    dialog: &BrowserDialog,
    client: Rect,
    parent: AnyWindowHandle,
    cx: &mut App,
) -> gpui::Result<FlyoutGeometry> {
    parent.update(cx, |_, window, cx| {
        let theme = cx.theme();
        let height = measure::card_height(dialog, theme, cx);
        let width = f32::from(card::WIDTH).min(client.width);
        FlyoutGeometry::card(width, height.into(), window, cx)
    })
}

/// What a press outside the card, Escape or the system closing the window does.
fn dismissal(session: WeakEntity<ShellSession>, dialog: &BrowserDialog) -> FlyoutDismissCallback {
    let id = dialog.id;
    let action = match dialog.placement {
        DialogPlacement::Anchored(_) if dialog.dismissal.outside_press => {
            Some(DialogAction::OutsidePress)
        }
        DialogPlacement::Anchored(_) | DialogPlacement::Page(_) | DialogPlacement::Window => {
            let closes = dialog.dismissal.close_button || dialog.dismissal.escape;
            closes.then_some(DialogAction::Close)
        }
    };
    Rc::new(move |cx| {
        if let Some(action) = &action {
            view::act(&session, id, action.clone(), cx);
        }
    })
}

fn after_open(
    session: WeakEntity<ShellSession>,
    dialog: &BrowserDialog,
    view: &Entity<DialogView>,
) -> FlyoutAfterOpenHook {
    let id = dialog.id;
    let dismissal = dialog.dismissal;
    let takes_focus = dialog.takes_focus;
    let (stays, cover) = match dialog.placement {
        DialogPlacement::Anchored(_) => (!dismissal.outside_press, Cover::Window),
        DialogPlacement::Page(_) => (true, Cover::Page),
        DialogPlacement::Window => (false, Cover::Modal),
    };
    let opens_list = dialog
        .fields
        .iter()
        .any(|field| matches!(field.control, DialogControl::Choice { .. }));
    let edits = dialog.has_editor();
    let view = view.downgrade();
    Rc::new(move |popup, window, cx| {
        crate::settings::dropdown::install(window, session.clone(), cx);
        popup.set_text_input_active(edits);
        popup.set_cover(cover);
        if stays {
            popup.stay_open();
        } else if opens_list {
            // Its own list takes the keyboard from the card.
            popup.dismiss_on_outside_press();
        }
        let session = session.clone();
        popup.set_on_escape(Some(Rc::new(move |cx| {
            if dismissal.escape {
                view::act(&session, id, DialogAction::Escape, cx);
            }
        })));
        drop(view.update(cx, |view, _| view.appear()));
        if takes_focus {
            let view = view.clone();
            window.on_next_frame(move |window, cx| {
                if window.is_window_active()
                    && let Some(view) = view.upgrade()
                {
                    view.update(cx, |view, cx| view.focus(window, cx));
                }
            });
        }
    })
}
