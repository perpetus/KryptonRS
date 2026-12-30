//! The menu of search engines under the address field's leading icon. It shows
//! icons only; their names are in tooltips and for assistive technology.

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, Bounds, Context, ElementId, Entity, FocusHandle, KeyDownEvent, Pixels,
    Render, Role, SharedString, Size, Subscription, WeakEntity, Window, WindowHandle, div, size,
    transformed,
};
use kr_core::core::ids::SearchEngineId;
use kr_ui::{
    ActiveTheme as _,
    popup_card::{DropdownFrame, open_centered_dropdown, render_dropdown},
    popup_entrance::AnchoredEntrance,
    tokens::engine_menu::ENGINE_MENU,
};

use crate::{
    FlyoutLightDismiss, ShellHost, ShellSession,
    chrome::{
        dropdown::{attach_dropdown_backdrop, menu_material},
        popup_backdrop::PopupBackdropHandle,
        tooltip::{tooltip_dismiss, tooltip_hover, tooltip_leave},
    },
};

use super::{engine_icon::EngineIcon, view::CommandBarView};

/// The open or opening menu, as the command bar keeps it.
pub(super) struct EngineMenu {
    open: Rc<Cell<bool>>,
    popup: Option<WindowHandle<EngineMenuView>>,
}

impl EngineMenu {
    /// Opens the menu below `anchor`, a rectangle in `window`.
    pub(super) fn open(
        session: &Entity<ShellSession>,
        anchor: Bounds<Pixels>,
        window: &Window,
        cx: &mut Context<CommandBarView>,
    ) -> Option<Self> {
        let session = session.read(cx);
        let engines = session.store().address_engines()?;
        if !engines.can_change {
            return None;
        }
        let current = engines.current.id;
        let choices: Vec<_> = engines
            .choices()
            .map(|engine| Choice {
                id: engine.id,
                name: SharedString::from(engine.name.clone()),
                icon: EngineIcon::of(engine, session),
            })
            .collect();
        let cursor = choices
            .iter()
            .position(|choice| choice.id == current)
            .filter(|_| window.last_input_was_keyboard());
        let material = menu_material(session);
        let host = Rc::clone(session.host());
        let frame = DropdownFrame::new(extent(choices.len()), window.scale_factor(), cx);
        let open = Rc::new(Cell::new(true));
        let opening = Opening {
            bar: cx.weak_entity(),
            parent: window.window_handle(),
            host,
            open: Rc::clone(&open),
            choices,
            current,
            cursor,
            frame,
        };
        let parent = opening.parent;
        let task = open_centered_dropdown(
            parent,
            anchor,
            ENGINE_MENU.menu_gap,
            frame,
            cx,
            move |window, cx| {
                let backdrop = attach_dropdown_backdrop(window, frame, material, cx);
                cx.new(|cx| EngineMenuView::new(opening, backdrop, window, cx))
            },
        );
        let pending = Rc::clone(&open);
        cx.spawn(async move |bar, cx| {
            let result = task.await;
            cx.update(|cx| {
                let Ok(popup) = result else {
                    log::warn!("command_bar: the search engine menu did not open");
                    pending.set(false);
                    drop(parent.update(cx, |_, window, cx| {
                        drop(bar.update(cx, |bar, cx| {
                            bar.engine_menu_closed(&pending, Closed::Dismissed, window, cx);
                        }));
                    }));
                    return;
                };
                let kept = pending.get()
                    && bar
                        .update(cx, |bar, _| bar.keep_engine_menu(&pending, popup))
                        .unwrap_or(false);
                if !kept {
                    drop(popup.update(cx, |menu, window, cx| menu.hide(window, cx)));
                }
            });
        })
        .detach();
        Some(Self { open, popup: None })
    }

    /// Whether this is the menu that `open` belongs to, and not a later one.
    pub(super) fn is(&self, open: &Rc<Cell<bool>>) -> bool {
        Rc::ptr_eq(&self.open, open)
    }

    pub(super) const fn set_popup(&mut self, popup: WindowHandle<EngineMenuView>) {
        self.popup = Some(popup);
    }

    /// Hides the menu before the command bar changes or goes away.
    pub(super) fn close(self, cx: &mut App) {
        if self.open.replace(false)
            && let Some(popup) = self.popup
        {
            drop(popup.update(cx, |menu, window, cx| menu.hide(window, cx)));
        }
    }
}

/// Why a menu closed by itself.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Closed {
    Chosen(SearchEngineId),
    Dismissed,
    /// Another window took the activation.
    Deactivated,
}

struct Choice {
    id: SearchEngineId,
    name: SharedString,
    icon: EngineIcon,
}

struct Opening {
    bar: WeakEntity<CommandBarView>,
    parent: AnyWindowHandle,
    host: Rc<dyn ShellHost>,
    open: Rc<Cell<bool>>,
    choices: Vec<Choice>,
    current: SearchEngineId,
    cursor: Option<usize>,
    frame: DropdownFrame,
}

fn extent(count: usize) -> Size<Pixels> {
    let rows = count.clamp(1, ENGINE_MENU.rows);
    let columns = count.div_ceil(ENGINE_MENU.rows).max(1);
    let length = |cells: usize| {
        #[expect(
            clippy::cast_precision_loss,
            reason = "a browser lists far fewer engines than an f32 counts"
        )]
        let cells = cells as f32;
        (ENGINE_MENU.cell_size + ENGINE_MENU.cell_gap) * cells - ENGINE_MENU.cell_gap
    };
    size(length(columns), length(rows))
}

/// The cell that `key` moves to from `from`. Cells run down each column.
fn step(from: usize, key: &str, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let rows = ENGINE_MENU.rows;
    Some(match key {
        "down" if from < last => from + 1,
        "up" => from.checked_sub(1).unwrap_or(last),
        "right" if from + rows <= last => from + rows,
        // The last column can be shorter than the one before it.
        "right" if from / rows < last / rows => last,
        "left" => from.checked_sub(rows).unwrap_or(from),
        "right" => from,
        "down" | "home" => 0,
        "end" => last,
        _ => return None,
    })
}

pub(super) struct EngineMenuView {
    opening: Opening,
    backdrop: Option<Box<dyn PopupBackdropHandle>>,
    entrance: AnchoredEntrance,
    focus: FocusHandle,
    was_active: bool,
    _activation: Subscription,
}

impl EngineMenuView {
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
        let focus = cx.focus_handle();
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
    /// the command bar's window, which still has the keyboard in its field.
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
        let bar = self.opening.bar.clone();
        let parent = self.opening.parent;
        let open = Rc::clone(&self.opening.open);
        cx.defer(move |cx| {
            drop(parent.update(cx, |_, window, cx| {
                drop(bar.update(cx, |bar, cx| {
                    bar.engine_menu_closed(&open, closed, window, cx);
                }));
            }));
        });
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        let key = match event.keystroke.key.as_str() {
            "tab" if modifiers.shift => "up",
            "tab" => "down",
            key => key,
        };
        let cursor = self.opening.cursor;
        match key {
            "escape" => self.close(Closed::Dismissed, window, cx),
            "up" if modifiers.alt => self.close(Closed::Dismissed, window, cx),
            "enter" | "space" if !event.is_held => {
                if let Some(choice) = cursor.and_then(|index| self.opening.choices.get(index)) {
                    self.close(Closed::Chosen(choice.id), window, cx);
                }
            }
            _ if modifiers.control || modifiers.alt || modifiers.platform => return,
            _ => {
                let choices = &self.opening.choices;
                let next = match cursor {
                    Some(from) => step(from, key, choices.len()),
                    // The first arrow shows where the current engine is.
                    None => step(0, key, choices.len()).map(|_| {
                        choices
                            .iter()
                            .position(|choice| choice.id == self.opening.current)
                            .unwrap_or(0)
                    }),
                };
                if next.is_none() {
                    return;
                }
                tooltip_dismiss(cx);
                self.opening.cursor = next;
                cx.notify();
            }
        }
        cx.stop_propagation();
    }

    fn hover(&mut self, index: usize, hovered: bool, window: &Window, cx: &mut Context<Self>) {
        let owner = ElementId::from(("search-engine", index));
        if !hovered {
            tooltip_leave(&owner, cx);
            if self.opening.cursor == Some(index) {
                self.opening.cursor = None;
                cx.notify();
            }
            return;
        }
        if let Some(choice) = self.opening.choices.get(index) {
            let host = Rc::clone(&self.opening.host);
            tooltip_hover(owner, choice.name.clone(), host, window, cx);
        }
        if self.opening.cursor != Some(index) {
            self.opening.cursor = Some(index);
            cx.notify();
        }
    }

    fn render_choice(
        &self,
        index: usize,
        choice: &Choice,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let highlight = theme.menu_highlight();
        let id = choice.id;
        let current = id == self.opening.current;
        let lit = self.opening.cursor == Some(index);
        let outline = if current {
            Some(theme.accent)
        } else {
            highlight.outline.filter(|_| lit)
        };
        div()
            .id(("search-engine", index))
            .role(Role::MenuItemRadio)
            .aria_label(choice.name.clone())
            .aria_toggled(if current {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .flex_none()
            .size(ENGINE_MENU.cell_size)
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme.corner(|corners| corners.menu_item, theme.sizes.app_menu.row_radius))
            .border(ENGINE_MENU.mark_width)
            .border_color(outline.unwrap_or_else(|| gpui::transparent_black().into()))
            .when(lit, |cell| cell.bg(highlight.hover))
            .active(move |cell| cell.bg(highlight.pressed))
            .on_hover(cx.listener(move |menu, hovered, window, cx| {
                menu.hover(index, *hovered, window, cx);
            }))
            .on_click(cx.listener(move |menu, _, window, cx| {
                menu.close(Closed::Chosen(id), window, cx);
            }))
            .child(choice.icon.clone().render(ENGINE_MENU.icon_size, cx))
    }
}

impl Render for EngineMenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let columns = self
            .opening
            .choices
            .chunks(ENGINE_MENU.rows)
            .enumerate()
            .map(|(column, choices)| {
                let first = column * ENGINE_MENU.rows;
                let cells = choices
                    .iter()
                    .enumerate()
                    .map(|(row, choice)| self.render_choice(first + row, choice, cx));
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(ENGINE_MENU.cell_gap)
                    .children(cells)
            });
        let body = div()
            .id("search-engine-menu")
            .track_focus(&self.focus)
            .role(Role::Menu)
            .aria_label(kr_i18n::t!("address-search-engine"))
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .flex()
            .gap(ENGINE_MENU.cell_gap)
            .children(columns);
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
