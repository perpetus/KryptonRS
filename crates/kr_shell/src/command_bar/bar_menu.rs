//! A menu that belongs to a button of the search bar or the chat. It has a
//! window of its own, and takes the keyboard while it's open.

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, AnyView, AnyWindowHandle, App, Bounds, Context, ElementId, Entity, FocusHandle,
    KeyDownEvent, Pixels, Render, Role, SharedString, Size, Subscription, Window, WindowHandle,
    div, transformed,
};
use kr_core::core::ids::{AgentRecordId, SearchEngineId};
use kr_ui::{
    popup_card::{DropdownFrame, open_centered_dropdown, render_dropdown},
    popup_entrance::AnchoredEntrance,
};

use crate::{
    FlyoutLightDismiss, ShellHost, ShellSession,
    chrome::{
        dropdown::{attach_dropdown_backdrop, menu_material},
        popup_backdrop::PopupBackdropHandle,
        tooltip::{tooltip_dismiss, tooltip_hover, tooltip_leave},
    },
};

/// The button that a menu belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BarMenuKind {
    SearchEngines,
    Models,
    /// The tabs that can come along with a question.
    Tabs,
    /// The saved chats.
    Chats,
}

/// What the user picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BarChoice {
    Engine(SearchEngineId),
    /// Goes on with a saved chat.
    Chat(AgentRecordId),
}

/// What a menu shows.
pub(crate) enum MenuContent {
    /// Items to choose one from, which closes the menu.
    List(Box<dyn MenuBody>),
    Panel(MenuPanel),
}

/// A view with controls of its own, which stays until the user closes it.
pub(crate) struct MenuPanel {
    pub(crate) view: AnyView,
    /// Takes the keyboard when the menu opens.
    pub(crate) focus: FocusHandle,
    pub(crate) extent: Size<Pixels>,
    pub(crate) label: SharedString,
}

/// The items of a menu. The menu itself keeps which one is highlighted.
pub(crate) trait MenuBody: 'static {
    fn label(&self) -> SharedString;
    fn extent(&self, cx: &App) -> Size<Pixels>;
    fn count(&self) -> usize;
    /// The item that is in use.
    fn current(&self) -> Option<usize>;
    /// The item that `key` moves to from `from`.
    fn step(&self, from: usize, key: &str) -> Option<usize>;
    fn choice(&self, index: usize) -> Option<BarChoice>;
    /// What a tooltip says about an item that shows no text.
    fn tooltip(&self, _index: usize) -> Option<SharedString> {
        None
    }
    /// Scrolls an item into view.
    fn reveal(&self, _index: usize) {}
    fn render(&self, cursor: Option<usize>, cx: &Context<BarMenuView>) -> AnyElement;
}

/// The view with the button that a menu belongs to.
pub(crate) trait MenuOwner: Sized + 'static {
    /// Takes over the window of the menu that `open` belongs to, unless that
    /// menu closed before its window was there.
    fn keep_menu(&mut self, open: &Rc<Cell<bool>>, popup: WindowHandle<BarMenuView>) -> bool;

    /// The menu closed by itself, or never opened.
    fn menu_closed(
        &mut self,
        open: &Rc<Cell<bool>>,
        closed: Closed,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
}

/// The open or opening menu, as its owner keeps it.
pub(crate) struct BarMenu {
    pub(crate) kind: BarMenuKind,
    open: Rc<Cell<bool>>,
    popup: Option<WindowHandle<BarMenuView>>,
}

impl BarMenu {
    /// Opens the menu `gap` below `anchor`, a rectangle in `window`.
    pub(crate) fn open<O: MenuOwner>(
        kind: BarMenuKind,
        content: MenuContent,
        session: &Entity<ShellSession>,
        (anchor, gap): (Bounds<Pixels>, Pixels),
        window: &Window,
        cx: &mut Context<O>,
    ) -> Self {
        let scale = window.scale_factor();
        let (cursor, frame) = match &content {
            MenuContent::List(body) => (
                body.current().filter(|_| window.last_input_was_keyboard()),
                DropdownFrame::new(body.extent(cx), scale, cx),
            ),
            MenuContent::Panel(panel) => (
                None,
                DropdownFrame::new(panel.extent, scale, cx).without_padding(),
            ),
        };
        let guard = session.read(cx);
        let material = menu_material(guard);
        let host = Rc::clone(guard.host());
        let open = Rc::new(Cell::new(true));
        let owner = cx.weak_entity();
        let opening = Opening {
            closed: Rc::new(move |open, closed, window, cx| {
                drop(owner.update(cx, |owner, cx| owner.menu_closed(open, closed, window, cx)));
            }),
            parent: window.window_handle(),
            host,
            open: Rc::clone(&open),
            content,
            cursor,
            frame,
        };
        let parent = opening.parent;
        let task = open_centered_dropdown(parent, anchor, gap, frame, cx, move |window, cx| {
            let backdrop = attach_dropdown_backdrop(window, frame, material, cx);
            cx.new(|cx| BarMenuView::new(opening, backdrop, window, cx))
        });
        let pending = Rc::clone(&open);
        cx.spawn(async move |bar, cx| {
            let result = task.await;
            cx.update(|cx| {
                let Ok(popup) = result else {
                    log::warn!("the menu for {kind:?} did not open");
                    pending.set(false);
                    drop(parent.update(cx, |_, window, cx| {
                        drop(bar.update(cx, |bar, cx| {
                            bar.menu_closed(&pending, Closed::Dismissed, window, cx);
                        }));
                    }));
                    return;
                };
                let kept = pending.get()
                    && bar
                        .update(cx, |bar, _| bar.keep_menu(&pending, popup))
                        .unwrap_or(false);
                if !kept {
                    drop(popup.update(cx, |menu, window, cx| menu.hide(window, cx)));
                }
            });
        })
        .detach();
        Self {
            kind,
            open,
            popup: None,
        }
    }

    /// Whether this is the menu that `open` belongs to, and not a later one.
    pub(crate) fn is(&self, open: &Rc<Cell<bool>>) -> bool {
        Rc::ptr_eq(&self.open, open)
    }

    pub(crate) const fn set_popup(&mut self, popup: WindowHandle<BarMenuView>) {
        self.popup = Some(popup);
    }

    /// Hides the menu before its owner changes or goes away.
    pub(crate) fn close(self, cx: &mut App) {
        if self.open.replace(false)
            && let Some(popup) = self.popup
        {
            drop(popup.update(cx, |menu, window, cx| menu.hide(window, cx)));
        }
    }
}

/// Why a menu closed by itself.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Closed {
    Chosen(BarChoice),
    Dismissed,
    /// Another window took the activation.
    Deactivated,
}

type OnClosed = dyn Fn(&Rc<Cell<bool>>, Closed, &mut Window, &mut App);

struct Opening {
    /// Tells the owner.
    closed: Rc<OnClosed>,
    parent: AnyWindowHandle,
    host: Rc<dyn ShellHost>,
    open: Rc<Cell<bool>>,
    content: MenuContent,
    /// The highlighted item of a list.
    cursor: Option<usize>,
    frame: DropdownFrame,
}

pub(crate) struct BarMenuView {
    opening: Opening,
    backdrop: Option<Box<dyn PopupBackdropHandle>>,
    entrance: AnchoredEntrance,
    focus: FocusHandle,
    was_active: bool,
    _activation: Subscription,
}

impl BarMenuView {
    fn new(
        opening: Opening,
        backdrop: Option<Box<dyn PopupBackdropHandle>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let card = opening.frame.card_bounds();
        let mut entrance = AnchoredEntrance::on_new_window(window);
        let motion = entrance.start(window.anchored_popup_anchor_bounds(), card, false, cx);
        if let Some(motion) = motion
            && backdrop.as_ref().is_some_and(|backdrop| {
                backdrop.expects_backdrop(cx) && !backdrop.play_anchor_entrance(motion)
            })
        {
            entrance.stop();
        }
        let focus = match &opening.content {
            MenuContent::List(_) => cx.focus_handle(),
            MenuContent::Panel(panel) => panel.focus.clone(),
        };
        focus.focus(window, cx);

        opening.host.popup_visibility_changed(window, true);
        let popup = window.window_handle();
        let weak = cx.weak_entity();
        let dismissed = weak.clone();
        opening.host.set_flyout_light_dismiss(
            window,
            Some(FlyoutLightDismiss {
                card,
                dismiss: Rc::new(move |cx| {
                    drop(popup.update(cx, |_, window, cx| {
                        drop(dismissed.update(cx, |menu, cx| {
                            menu.close(Closed::Dismissed, window, cx);
                        }));
                    }));
                }),
            }),
        );
        window.on_window_should_close(cx, move |window, cx| {
            let weak = weak.clone();
            window.defer(cx, move |window, cx| {
                drop(weak.update(cx, |menu, cx| menu.close(Closed::Dismissed, window, cx)));
            });
            false
        });
        let activation = cx.observe_window_activation(window, |menu, window, cx| {
            if window.is_window_active() {
                menu.was_active = true;
            } else if menu.was_active {
                menu.close(Closed::Deactivated, window, cx);
            }
        });
        if let MenuContent::List(body) = &opening.content
            && let Some(current) = body.current()
        {
            body.reveal(current);
        }
        Self {
            opening,
            backdrop,
            entrance,
            focus,
            was_active: window.is_window_active(),
            _activation: activation,
        }
    }

    /// Takes the menu off the screen. Hiding it hands the activation back to
    /// the owner's window, which still has the keyboard in its field.
    fn hide(&self, window: &mut Window, cx: &mut App) {
        tooltip_dismiss(cx);
        self.opening.host.set_flyout_light_dismiss(window, None);
        window.hide_anchored_popup();
        self.opening.host.popup_visibility_changed(window, false);
        window.remove_window();
    }

    fn close(&self, closed: Closed, window: &mut Window, cx: &mut Context<Self>) {
        if !self.opening.open.replace(false) {
            return;
        }
        self.hide(window, cx);
        let tell = Rc::clone(&self.opening.closed);
        let parent = self.opening.parent;
        let open = Rc::clone(&self.opening.open);
        cx.defer(move |cx| {
            drop(parent.update(cx, |_, window, cx| tell(&open, closed, window, cx)));
        });
    }

    pub(crate) fn choose(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let MenuContent::List(body) = &self.opening.content
            && let Some(choice) = body.choice(index)
        {
            self.close(Closed::Chosen(choice), window, cx);
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        let key = match event.keystroke.key.as_str() {
            "tab" if modifiers.shift => "up",
            "tab" => "down",
            key => key,
        };
        let cursor = self.opening.cursor;
        match (key, &self.opening.content) {
            ("escape", _) => self.close(Closed::Dismissed, window, cx),
            ("up", _) if modifiers.alt => self.close(Closed::Dismissed, window, cx),
            // What the panel left alone ends it, as in a dialog.
            ("enter", MenuContent::Panel(_)) if !event.is_held => {
                self.close(Closed::Dismissed, window, cx);
            }
            (_, MenuContent::Panel(_)) => return,
            ("enter" | "space", _) if !event.is_held => {
                if let Some(index) = cursor {
                    self.choose(index, window, cx);
                }
            }
            _ if modifiers.control || modifiers.alt || modifiers.platform => return,
            (_, MenuContent::List(body)) => {
                let next = match cursor {
                    Some(from) => body.step(from, key),
                    // The first arrow shows where the current item is.
                    None => body.step(0, key).map(|_| body.current().unwrap_or(0)),
                };
                let Some(next) = next.filter(|next| *next < body.count()) else {
                    return;
                };
                tooltip_dismiss(cx);
                body.reveal(next);
                self.opening.cursor = Some(next);
                cx.notify();
            }
        }
        cx.stop_propagation();
    }

    pub(crate) fn hover(
        &mut self,
        index: usize,
        hovered: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let owner = ElementId::from(("command-bar-menu-item", index));
        if !hovered {
            tooltip_leave(&owner, cx);
            if self.opening.cursor == Some(index) {
                self.opening.cursor = None;
                cx.notify();
            }
            return;
        }
        if let MenuContent::List(body) = &self.opening.content
            && let Some(name) = body.tooltip(index)
        {
            let host = Rc::clone(&self.opening.host);
            tooltip_hover(owner, name, host, window, cx);
        }
        if self.opening.cursor != Some(index) {
            self.opening.cursor = Some(index);
            cx.notify();
        }
    }
}

/// Closes the menu whose panel fills this window.
pub(crate) fn close_panel(window: &Window, cx: &mut App) {
    window.defer(cx, |window, cx| {
        if let Some(Some(menu)) = window.root::<BarMenuView>() {
            menu.update(cx, |menu, cx| menu.close(Closed::Dismissed, window, cx));
        }
    });
}

/// Does what the user picked in a menu of the bar.
pub(crate) fn apply_choice(
    session: &mut ShellSession,
    choice: &BarChoice,
    cx: &mut Context<ShellSession>,
) {
    match choice {
        BarChoice::Engine(engine) => session.choose_address_engine(*engine, cx),
        BarChoice::Chat(chat) => session.open_saved_chat(*chat, cx),
    }
}

impl Render for BarMenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = div()
            .id("command-bar-menu")
            .on_key_down(cx.listener(Self::on_key))
            .size_full();
        let body = match &self.opening.content {
            MenuContent::List(list) => body
                .track_focus(&self.focus)
                .role(Role::Menu)
                .aria_label(list.label())
                .child(list.render(self.opening.cursor, cx)),
            MenuContent::Panel(panel) => body
                .role(Role::Dialog)
                .aria_label(panel.label.clone())
                .child(panel.view.clone()),
        };
        let clear = self
            .backdrop
            .as_ref()
            .is_some_and(|backdrop| backdrop.expects_backdrop(cx));
        let frame = self.opening.frame;
        let menu = render_dropdown(frame, clear, body, window, cx);
        let card = frame.card_bounds();
        let layer = Bounds::new(gpui::Point::default(), window.viewport_size());
        if let Some(sample) = self.entrance.sample(layer, window, cx) {
            window.set_anchored_popup_hit_bounds(Some(sample.input_bounds(card)));
            transformed(menu, sample.transform).into_any_element()
        } else {
            window.set_anchored_popup_hit_bounds(Some(card));
            menu
        }
    }
}
