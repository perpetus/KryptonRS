//! Owned editing flyout for any text input.

use std::{cell::Cell, collections::HashMap, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, Context, EntityId, FocusHandle, Focusable, Font, FontWeight, Global,
    Render, SharedString, Subscription, TextRun, WeakEntity, Window, WindowHandle, WindowId, div,
    px, relative, size,
};
use kr_i18n::t;

use crate::{
    ActiveTheme as _, MenuRow, MenuSeparator, TextInput, TextInputContextItem,
    TextInputContextMenu,
    combo_box::popup::{DropdownMaterial, DropdownMaterialFactory},
    layout_rounding::round_layout,
    popup_card::{DropdownFrame, open_pointer_dropdown, render_dropdown},
    tokens::menus::MENU_LINE_HEIGHT,
};

/// Registers and unregisters the popup with the owner application's input routing.
pub type EditMenuVisibility = Rc<dyn Fn(&Window, bool)>;

/// Per-window hooks for native Menu material and popup registration.
#[derive(Clone, Default)]
pub struct EditMenuConfig {
    /// Native backdrop factory.
    pub material: Option<DropdownMaterialFactory>,
    /// Observer for popup ownership.
    pub visibility: Option<EditMenuVisibility>,
}

impl EditMenuConfig {
    fn set_visible(&self, window: &Window, visible: bool) {
        if let Some(visibility) = &self.visibility {
            visibility(window, visible);
        }
    }
}

#[derive(Default)]
struct EditMenus {
    owners: HashMap<WindowId, EditMenuConfig>,
    active: HashMap<WindowId, Active>,
}
impl Global for EditMenus {}

struct Active {
    input: EntityId,
    valid: Rc<Cell<bool>>,
    popup: Option<WindowHandle<EditMenuView>>,
}

fn init(cx: &mut App) {
    if !cx.has_global::<EditMenus>() {
        cx.set_global(EditMenus::default());
        cx.on_window_closed(|cx, owner| {
            close(owner, cx);
            cx.global_mut::<EditMenus>().owners.remove(&owner);
        })
        .detach();
    }
}

/// Installs native hooks for edit menus opened by input fields inside this window.
pub fn configure(owner: &Window, config: EditMenuConfig, cx: &mut App) {
    init(cx);
    cx.global_mut::<EditMenus>()
        .owners
        .insert(owner.window_handle().window_id(), config);
}

/// Whether an input owns the open or pending flyout.
pub fn is_open_for(owner: WindowId, input: EntityId, cx: &App) -> bool {
    cx.try_global::<EditMenus>()
        .and_then(|menus| menus.active.get(&owner))
        .is_some_and(|active| active.input == input && active.valid.get())
}

/// Dismisses an owner's edit menu before scrolling, hiding or destroying it.
pub fn close(owner: WindowId, cx: &mut App) {
    if !cx.has_global::<EditMenus>() {
        return;
    }
    if let Some(active) = cx.global_mut::<EditMenus>().active.remove(&owner) {
        active.valid.set(false);
        if let Some(popup) = active.popup {
            drop(popup.update(cx, |view, window, cx| view.close(None, window, cx)));
        }
    }
}

pub(crate) fn open(
    input: WeakEntity<TextInput>,
    menu: TextInputContextMenu,
    window: &Window,
    cx: &mut App,
) {
    if menu.items.is_empty() || !window.is_window_active() {
        return;
    }
    if !input
        .upgrade()
        .is_some_and(|input| input.focus_handle(cx).is_focused(window))
    {
        return;
    }
    init(cx);
    let parent = window.window_handle();
    let owner = parent.window_id();
    close(owner, cx);
    let frame = frame_for(&menu, window, cx);
    let valid = Rc::new(Cell::new(true));
    let menus = cx.global_mut::<EditMenus>();
    let config = menus.owners.get(&owner).cloned().unwrap_or_default();
    menus.active.insert(
        owner,
        Active {
            input: input.entity_id(),
            valid: Rc::clone(&valid),
            popup: None,
        },
    );
    let pending = Rc::clone(&valid);
    let task = open_pointer_dropdown(parent, menu.position, frame, cx, move |window, cx| {
        cx.new(|cx| {
            EditMenuView::new(
                menu.items, parent, input, config, frame, pending, window, cx,
            )
        })
    });
    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| {
            let Ok(popup) = result else {
                valid.set(false);
                return;
            };
            if valid.get()
                && let Some(active) = cx.global_mut::<EditMenus>().active.get_mut(&owner)
                && Rc::ptr_eq(&active.valid, &valid)
            {
                active.popup = Some(popup);
            } else {
                drop(popup.update(cx, |view, window, cx| view.close(None, window, cx)));
            }
        });
    })
    .detach();
}

fn frame_for(menu: &TextInputContextMenu, window: &Window, cx: &App) -> DropdownFrame {
    let theme = cx.theme();
    let metrics = theme.menu_metrics();
    let font_size = theme.scale_font(metrics.font_size);
    let face = Font {
        family: theme.typography.family.clone(),
        weight: FontWeight::NORMAL,
        ..Font::default()
    };
    let width = |text: SharedString| {
        let run = TextRun {
            len: text.len(),
            font: face.clone(),
            color: theme.palette.text.into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window
            .text_system()
            .shape_line(text, font_size, &[run], None)
            .width
    };
    let row = metrics.row_height(font_size) + 2.0 * metrics.row_margin_block;
    let separator = round_layout(px(1.0), window) + 2.0 * metrics.separator_padding_block;
    let mut natural_width = px(0.0);
    let mut natural_height = px(0.0);
    for item in &menu.items {
        if let Some((label, _, shortcut)) = label(item) {
            let mut extent = width(label);
            if let Some(shortcut) = shortcut {
                extent += theme.sizes.app_menu.icon_gap + width(shortcut.into());
            }
            natural_width = natural_width.max(extent);
            natural_height += row;
        } else {
            natural_height += separator;
        }
    }
    let insets = metrics.icon_size
        + metrics.icon_gap
        + 2.0 * (metrics.row_margin_inline + metrics.row_padding_inline);
    let content = size(natural_width + insets, natural_height);
    let content = window.display(cx).map_or(content, |display| {
        let limit = display.visible_bounds().size;
        size(
            content.width.min(limit.width),
            content.height.min(limit.height),
        )
    });
    DropdownFrame::new(content, window.scale_factor(), cx)
}

fn label(
    item: &TextInputContextItem,
) -> Option<(SharedString, Option<&'static str>, Option<&'static str>)> {
    Some(match item {
        TextInputContextItem::ReplaceSpelling { replacement, .. } => {
            (replacement.clone(), None, None)
        }
        TextInputContextItem::AddToDictionary { .. } => {
            (t!("menu-spell-add-to-dictionary"), None, None)
        }
        TextInputContextItem::IgnoreWord { .. } => (t!("menu-spell-ignore"), None, None),
        TextInputContextItem::DeleteRepeated { .. } => {
            (t!("menu-spell-delete-repeated"), None, None)
        }
        TextInputContextItem::Separator => return None,
        TextInputContextItem::Cut { .. } => (t!("menu-cut"), Some("\u{E8C6}"), Some("Ctrl+X")),
        TextInputContextItem::Copy { .. } => (t!("menu-copy"), Some("\u{E8C8}"), Some("Ctrl+C")),
        TextInputContextItem::Paste { .. } => (t!("menu-paste"), Some("\u{E77F}"), Some("Ctrl+V")),
        TextInputContextItem::Undo => (t!("menu-undo"), Some("\u{E7A7}"), Some("Ctrl+Z")),
        TextInputContextItem::Redo => (t!("menu-redo"), Some("\u{E7A6}"), Some("Ctrl+Y")),
        TextInputContextItem::SelectAll { .. } => {
            (t!("menu-select-all"), Some("\u{E8B3}"), Some("Ctrl+A"))
        }
    })
}

struct EditMenuView {
    items: Vec<TextInputContextItem>,
    parent: AnyWindowHandle,
    input: WeakEntity<TextInput>,
    config: EditMenuConfig,
    frame: DropdownFrame,
    backdrop: Option<DropdownMaterial>,
    focus: FocusHandle,
    selected: Option<usize>,
    open: Rc<Cell<bool>>,
    was_active: bool,
    _activation: Subscription,
}

impl EditMenuView {
    #[expect(
        clippy::too_many_arguments,
        reason = "the owned popup receives its complete opening snapshot"
    )]
    fn new(
        items: Vec<TextInputContextItem>,
        parent: AnyWindowHandle,
        input: WeakEntity<TextInput>,
        config: EditMenuConfig,
        frame: DropdownFrame,
        open: Rc<Cell<bool>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        config.set_visible(window, true);
        cx.on_release(|this, _| this.open.set(false)).detach();
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let weak = weak.clone();
            window.defer(cx, move |window, cx| {
                drop(weak.update(cx, |view: &mut Self, cx| view.close(None, window, cx)));
            });
            false
        });
        let activation = cx.observe_window_activation(window, |this: &mut Self, window, cx| {
            if window.is_window_active() {
                this.was_active = true;
            } else if this.was_active {
                this.close(None, window, cx);
            }
        });
        Self {
            items,
            parent,
            input,
            backdrop: config
                .material
                .as_ref()
                .and_then(|factory| factory(window, frame.card_bounds(), cx)),
            config,
            frame,
            focus,
            open,
            selected: None,
            was_active: window.is_window_active(),
            _activation: activation,
        }
    }

    fn close(
        &self,
        command: Option<TextInputContextItem>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Give the native popup's generation-checked hand-back a chance before hiding.
        window.hide_anchored_popup();
        self.config.set_visible(window, false);
        self.open.set(false);
        let input = self.input.clone();
        let parent = self.parent;
        cx.defer(move |cx| {
            drop(parent.update(cx, |_, window, cx| {
                drop(input.update(cx, |input, cx| {
                    if window.is_window_active() {
                        input.focus_handle(cx).focus(window, cx);
                    }
                    if let Some(command) = command {
                        input.apply_context_item(command, window, cx);
                    }
                }));
            }));
        });
        window.remove_window();
    }

    fn on_key(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => self.close(None, window, cx),
            "enter" => {
                if let Some(item) = self
                    .selected
                    .and_then(|index| self.items.get(index))
                    .cloned()
                {
                    self.close(Some(item), window, cx);
                }
            }
            "down" | "up" => {
                let len = self.items.len();
                let forward = event.keystroke.key == "down";
                let start = self
                    .selected
                    .unwrap_or_else(|| if forward { len.saturating_sub(1) } else { 0 });
                self.selected = (1..=len)
                    .map(|step| (start + if forward { step } else { len - step }) % len)
                    .find(|&index| {
                        self.items
                            .get(index)
                            .is_some_and(|item| !matches!(item, TextInputContextItem::Separator))
                    });
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for EditMenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = div()
            .id("text-edit-menu")
            .track_focus(&self.focus)
            .role(gpui::Role::Menu)
            .on_key_down(cx.listener(Self::on_key))
            .flex()
            .flex_col()
            .size_full()
            .overflow_y_scroll()
            .line_height(relative(MENU_LINE_HEIGHT))
            .children(self.items.iter().enumerate().map(|(index, item)| {
                let Some((label, glyph, shortcut)) = label(item) else {
                    return MenuSeparator::new().into_any_element();
                };
                let command = item.clone();
                MenuRow::new(("text-edit-command", index), label)
                    .reserve_icon_slot(true)
                    .selected(self.selected == Some(index))
                    .when_some(glyph, |row, glyph| row.glyph(glyph, None))
                    .when_some(shortcut, MenuRow::shortcut)
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.close(Some(command.clone()), window, cx);
                    }))
                    .into_any_element()
            }));
        let clear = self
            .backdrop
            .as_ref()
            .is_some_and(|backdrop| backdrop.expected(cx));
        render_dropdown(self.frame, clear, body, window, cx)
    }
}
