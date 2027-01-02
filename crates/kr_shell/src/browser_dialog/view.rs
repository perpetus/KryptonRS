//! One browser dialog: its card, its commands and what the user does in it.

use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc, time::Instant};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, Focusable as _, FontWeight, KeyDownEvent,
    ObjectFit, Render, RenderImage, Role, SharedString, WeakEntity, Window, canvas, div, img, px,
};
use kr_core::{
    core::ids::{DialogId, ImageId},
    model::browser_dialog::{
        BrowserDialog, DialogAction, DialogButton, DialogButtonRole, DialogControl, DialogPlacement,
    },
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, FocusStop, Icon, IconButton, IconRole, TextInput, TextInputPolicy, Theme,
    tokens::{
        browser_dialog::{self as tokens, card},
        multi_page::dialog,
        workspace::dialog as width,
    },
};

use crate::{
    ShellSession,
    chrome::{
        content_dialog::{DialogLook, dialog_button, dialog_commands, dialog_title},
        image_cache::StoreImageCache,
        text_measure::TextMeasure,
    },
};

/// A place that Tab stops at.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Control {
    Button(DialogButtonRole),
    Close,
    Field(u64),
    /// A link in a field's text.
    Link(u64, usize),
}

/// Reports the height a card's content takes.
pub(super) type HeightCallback = Rc<dyn Fn(f32, &mut App)>;

pub(super) struct DialogView {
    session: WeakEntity<ShellSession>,
    /// Kept while the dialog closes, when the browser has dropped it.
    dialog: BrowserDialog,
    inputs: Vec<(u64, Entity<TextInput>)>,
    images: StoreImageCache,
    icon: Option<Arc<RenderImage>>,
    field_icons: HashMap<u64, Arc<RenderImage>>,
    handles: RefCell<HashMap<Control, FocusHandle>>,
    /// When the dialog appeared, until its buttons work.
    appeared: Option<Instant>,
    on_height: Option<HeightCallback>,
    focus_requested: bool,
}

impl DialogView {
    pub(super) fn new(
        session: WeakEntity<ShellSession>,
        dialog: BrowserDialog,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            session,
            dialog,
            inputs: Vec::new(),
            images: StoreImageCache::default(),
            icon: None,
            field_icons: HashMap::new(),
            handles: RefCell::default(),
            appeared: None,
            on_height: None,
            focus_requested: false,
        };
        view.sync_inputs(cx);
        view.sync_images(cx);
        view
    }

    pub(super) fn set_dialog(&mut self, dialog: &BrowserDialog, cx: &mut Context<Self>) {
        if self.dialog != *dialog {
            self.dialog.clone_from(dialog);
            self.sync_inputs(cx);
        }
        self.sync_images(cx);
        cx.notify();
    }

    pub(super) fn on_height(&mut self, callback: HeightCallback) {
        self.on_height = Some(callback);
    }

    /// Takes the keyboard back for the open dialog.
    pub(super) fn request_focus(&mut self, cx: &mut Context<Self>) {
        self.focus_requested = true;
        cx.notify();
    }

    /// Starts the moment in which the dialog ignores its buttons.
    pub(super) fn appear(&mut self) {
        self.appeared = Some(Instant::now());
    }

    pub(super) fn act(&self, action: DialogAction, cx: &mut Context<Self>) {
        let answers = matches!(
            action,
            DialogAction::Press(_) | DialogAction::Activate { .. } | DialogAction::OpenLink { .. }
        );
        if answers
            && self
                .appeared
                .is_some_and(|appeared| appeared.elapsed() < tokens::INPUT_GUARD)
        {
            return;
        }
        act(&self.session, self.dialog.id, action, cx);
    }

    /// Moves the keyboard to where the browser wants it, or to a button: the one
    /// that Enter presses, and otherwise the one that changes nothing.
    pub(super) fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.dialog.initial_focus {
            if let Some(input) = self.input(field).cloned() {
                input.update(cx, |input, cx| input.select_all(Some(window), cx));
                input.focus_handle(cx).focus(window, cx);
                return;
            }
            if self.dialog.field(field).is_some_and(|field| field.enabled) {
                self.handle(Control::Field(field), cx).focus(window, cx);
                return;
            }
        }
        if let Some(button) = self.dialog.first_button() {
            self.handle(Control::Button(button.role), cx)
                .focus(window, cx);
        }
    }

    pub(super) fn input(&self, field: u64) -> Option<&Entity<TextInput>> {
        self.inputs
            .iter()
            .find(|(id, _)| *id == field)
            .map(|(_, input)| input)
    }

    pub(super) fn image(&self, field: u64) -> Option<Arc<RenderImage>> {
        self.field_icons.get(&field).cloned()
    }

    /// The control's focus, kept across renders.
    pub(super) fn handle(&self, control: Control, cx: &App) -> FocusHandle {
        self.handles
            .borrow_mut()
            .entry(control)
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    fn sync_inputs(&mut self, cx: &mut Context<Self>) {
        let mut known = std::mem::take(&mut self.inputs);
        for field in &self.dialog.fields {
            let DialogControl::Text { label, value } = &field.control else {
                continue;
            };
            let input = known
                .iter()
                .position(|(id, _)| *id == field.id)
                .map_or_else(
                    || Self::create_input(field.id, cx),
                    |index| known.swap_remove(index).1,
                );
            let name = if field.accessible_name.is_empty() {
                label
            } else {
                &field.accessible_name
            };
            input.update(cx, |input, cx| {
                input.set_label(name.clone(), cx);
                input.set_read_only(!field.enabled, cx);
                if input.value() != value {
                    input.set_value(value.clone(), cx);
                }
            });
            self.inputs.push((field.id, input));
        }
    }

    fn create_input(field: u64, cx: &mut Context<Self>) -> Entity<TextInput> {
        let view = cx.weak_entity();
        cx.new(|cx| {
            let id = SharedString::from(format!("dialog-input-{field}"));
            let mut input = TextInput::new(id, "", cx);
            // The text may be for a page, so nothing here learns from it.
            input.set_policy(
                TextInputPolicy {
                    spell_check: false,
                    text_prediction: false,
                    ..TextInputPolicy::default()
                },
                cx,
            );
            drop(input.focus_handle(cx).tab_stop(true));
            input.on_change(move |text, _, cx| {
                let view = view.clone();
                let text = text.to_owned();
                cx.defer(move |cx| {
                    drop(view.update(cx, |view, cx| {
                        view.act(DialogAction::SetText { field, text }, cx);
                    }));
                });
            });
            input
        })
    }

    /// Decodes the icons. A dropped one stays while the dialog closes.
    fn sync_images(&mut self, cx: &App) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let store = session.read(cx).store().images();
        self.images.reconcile(store);
        let mut resolve = |id: ImageId| self.images.resolve(id, store);
        if let Some(icon) = self.dialog.icon.and_then(&mut resolve) {
            self.icon = Some(icon);
        }
        for field in &self.dialog.fields {
            if let DialogControl::Command { icon: Some(id), .. } = &field.control
                && let Some(icon) = resolve(*id)
            {
                self.field_icons.insert(field.id, icon);
            }
        }
    }

    /// Enter presses the default button, unless the focused control has a use
    /// for it.
    fn on_enter(&self, event: &KeyDownEvent, window: &Window, cx: &mut Context<Self>) {
        if event.keystroke.key != "enter" || event.keystroke.modifiers.modified() {
            return;
        }
        let own = self.handles.borrow().iter().any(|(control, handle)| {
            let pressed = match control {
                Control::Button(_) | Control::Close | Control::Link(..) => true,
                Control::Field(id) => self
                    .dialog
                    .field(*id)
                    .is_some_and(|field| matches!(field.control, DialogControl::Command { .. })),
            };
            pressed && handle.is_focused(window)
        });
        if own {
            return;
        }
        if let Some(role) = self.dialog.default_button().map(|button| button.role)
            && !event.is_held
        {
            self.act(DialogAction::Press(role), cx);
        }
        cx.stop_propagation();
    }

    fn on_tab(event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
        let modifiers = event.keystroke.modifiers;
        if event.keystroke.key != "tab" || modifiers.control || modifiers.alt || modifiers.platform
        {
            return;
        }
        if modifiers.shift {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
        cx.stop_propagation();
    }

    fn button(&self, button: &DialogButton, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        let role = button.role;
        let id = match role {
            DialogButtonRole::Accept => "dialog-accept",
            DialogButtonRole::Cancel => "dialog-cancel",
            DialogButtonRole::Extra => "dialog-extra",
        };
        let label = SharedString::from(button.label.clone());
        let radius = theme.resolve_radius(theme.radii.button);
        let control = if button.link {
            div()
                .id(id)
                .role(Role::Link)
                .flex_1()
                .min_h(dialog::BUTTON_HEIGHT)
                .flex()
                .items_center()
                .rounded(radius)
                .text_color(theme.accent)
                .cursor_pointer()
                .hover(Styled::underline)
                .child(label)
        } else {
            dialog_button(id, label, button.prominent, button.enabled, theme).px(dialog::BUTTON_GAP)
        };
        let control = if button.accessible_name.is_empty() {
            control.aria_label(button.label.clone())
        } else {
            control.aria_label(button.accessible_name.clone())
        };
        if !button.enabled {
            return control.into_any_element();
        }
        FocusStop::new(
            control.on_click(cx.listener(move |view, _, _, cx| {
                view.act(DialogAction::Press(role), cx);
            })),
            radius,
        )
        .handle(self.handle(Control::Button(role), cx))
        .into_any_element()
    }

    /// The commands side by side, or above each other when their labels don't
    /// fit into `room`.
    fn commands(
        &self,
        row: Div,
        room: gpui::Pixels,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let buttons: Vec<_> = [
            DialogButtonRole::Accept,
            DialogButtonRole::Extra,
            DialogButtonRole::Cancel,
        ]
        .into_iter()
        .filter_map(|role| self.dialog.button(role))
        .collect();
        if buttons.is_empty() {
            return None;
        }
        let measure = TextMeasure::new(theme, cx);
        let widest = buttons
            .iter()
            .map(|button| measure.width(&button.label, theme.typography.size))
            .fold(px(0.0), gpui::Pixels::max)
            + (dialog::BUTTON_GAP + px(1.0)) * 2.0;
        let (shown, gaps) = match buttons.len() {
            1 => (1.0, 0.0),
            2 => (2.0, 1.0),
            _ => (3.0, 2.0),
        };
        let stacked = widest * shown + dialog::BUTTON_GAP * gaps > room;
        let controls = buttons
            .iter()
            .map(|button| self.button(button, theme, cx))
            .collect::<Vec<_>>();
        Some(if stacked {
            // Shrinking belongs to a row; a column keeps each button's height.
            row.flex_col().children(
                controls
                    .into_iter()
                    .map(|control| div().flex().flex_none().w_full().child(control)),
            )
        } else {
            // A lone button keeps to the end, as in a system dialog.
            row.when(controls.len() == 1, |row| row.child(div().flex_1()))
                .children(controls)
        })
    }

    fn header(&self, title: Option<Div>, cx: &Context<Self>) -> Option<Div> {
        let close = self.dialog.dismissal.close_button.then(|| {
            IconButton::new(
                "dialog-close",
                Icon::Role(IconRole::Close),
                t!("browser-dialog-close"),
            )
            .focus_handle(self.handle(Control::Close, cx))
            .on_click(cx.listener(|view, _, _, cx| view.act(DialogAction::Close, cx)))
        });
        if title.is_none() && close.is_none() && self.icon.is_none() {
            return None;
        }
        let icon = self.icon.clone().map(|icon| {
            img(icon)
                .flex_none()
                .size(tokens::ICON_SIZE)
                .object_fit(ObjectFit::Contain)
        });
        Some(
            div()
                .flex()
                .flex_none()
                .items_start()
                .gap(dialog::HEADER_GAP)
                .children(icon)
                .child(div().flex_1().min_w_0().children(title))
                .children(close),
        )
    }

    fn rows(
        &self,
        footnotes: bool,
        theme: &Theme,
        window: &Window,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        self.dialog
            .fields
            .iter()
            .filter(|field| field.footnote == footnotes)
            .map(|field| {
                div()
                    .flex_none()
                    .w_full()
                    .child(self.field(field, theme, window, cx))
                    .into_any_element()
            })
            .collect()
    }

    fn subtitle(&self, theme: &Theme) -> Option<Div> {
        (!self.dialog.subtitle.is_empty()).then(|| {
            div()
                .flex_none()
                .text_color(theme.palette.text_muted)
                .child(self.dialog.subtitle.clone())
        })
    }

    /// A dialog over the page or the window.
    fn covering(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let viewport = window.viewport_size();
        let look = DialogLook::new(theme).with_base(theme.palette.overlay);
        let title = (!self.dialog.title.is_empty())
            .then(|| dialog_title(SharedString::from(self.dialog.title.clone())));
        let widest = width::MAX_WIDTH.min(viewport.width);
        let footnotes = self.rows(true, theme, window, cx);
        look.card(viewport, theme)
            .min_w(width::MIN_WIDTH.min(viewport.width))
            .max_w(widest)
            .child(
                look.scrolling("dialog-body")
                    .flex_auto()
                    .children(self.header(title, cx))
                    .children(self.subtitle(theme))
                    .children(self.rows(false, theme, window, cx)),
            )
            .children(self.commands(
                dialog_commands(),
                widest - (dialog::PADDING + look.stroke_width()) * 2.0,
                theme,
                cx,
            ))
            .when(!footnotes.is_empty(), |card| {
                card.child(
                    div()
                        .flex_none()
                        .px(dialog::PADDING)
                        .pb(dialog::PADDING)
                        .text_color(theme.palette.text_muted)
                        .children(footnotes),
                )
            })
    }

    /// The content of a card beside a control. The popup draws the card.
    fn anchored(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let title = (!self.dialog.title.is_empty()).then(|| {
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(self.dialog.title.clone())
        });
        let report = self.on_height.clone();
        let border = f32::from(theme.sizes.menu.border_width);
        div()
            .relative()
            .w_full()
            .p(card::PADDING)
            .flex()
            .flex_col()
            .gap(card::GAP)
            .font_family(theme.typography.family.clone())
            .text_size(theme.scale_font(theme.typography.size))
            .text_color(theme.palette.text)
            .children(self.header(title, cx))
            .children(self.subtitle(theme))
            .children(self.rows(false, theme, window, cx))
            .children(self.commands(
                div().flex().flex_none().gap(dialog::BUTTON_GAP),
                card::WIDTH - (card::PADDING + theme.sizes.menu.border_width) * 2.0,
                theme,
                cx,
            ))
            .children(self.rows(true, theme, window, cx))
            .when_some(report, |content, report| {
                content.child(
                    canvas(
                        move |bounds, _, cx| {
                            let height = f32::from(bounds.size.height) + border * 2.0;
                            cx.defer(move |cx| report(height, cx));
                        },
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
            })
    }
}

/// Sends what the user did, once the current update has ended.
pub(super) fn act(
    session: &WeakEntity<ShellSession>,
    dialog: DialogId,
    action: DialogAction,
    cx: &mut App,
) {
    let session = session.clone();
    cx.defer(move |cx| {
        drop(session.update(cx, |session, cx| {
            session.act_on_dialog(dialog, action, cx);
        }));
    });
}

impl Render for DialogView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.focus_requested) {
            if let Some(session) = self.session.upgrade() {
                let host = Rc::clone(session.read(cx).host());
                host.focus_resting_popup(window);
            }
            self.focus(window, cx);
        }
        let theme = cx.theme().clone();
        let content = if matches!(self.dialog.placement, DialogPlacement::Anchored(_)) {
            self.anchored(&theme, window, cx)
        } else {
            self.covering(&theme, window, cx)
        };
        let name = if self.dialog.accessible_title.is_empty() {
            &self.dialog.title
        } else {
            &self.dialog.accessible_title
        };
        content
            .id("browser-dialog")
            .role(if self.dialog.alert {
                Role::AlertDialog
            } else {
                Role::Dialog
            })
            .aria_label(name.clone())
            .when(self.dialog.alert, |content| {
                content.aria_description(self.dialog.message())
            })
            .capture_key_down(cx.listener(|view, event, window, cx| {
                view.on_enter(event, window, cx);
            }))
            .on_key_down(Self::on_tab)
    }
}
