//! What the find bar shows: the text with its options, the count, and the
//! buttons.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, Entity, FocusHandle, Focusable as _, FontWeight, KeyDownEvent, Role,
    SharedString, Stateful, Subscription, Toggled, WeakEntity, Window, WindowId, div, px,
};
use kr_core::{
    core::{flags::Flags, geometry::Rect},
    model::find_bar::{FindAction, FindBar, FindOption, FindQuery, FindResult},
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, Appearance, FocusStop, HoverFill, Icon, IconButton, IconRole, IconSurface,
    IconView, TextInput, TextInputPolicy, Theme,
    tokens::{boost_editor::text_box, find_bar as tokens},
};

use super::{
    act,
    keys::{self, Command},
};
use crate::{
    ShellSession,
    chrome::tooltip::{hover_tooltip, tooltip_dismiss},
};

/// The places Tab stops at besides the text field, in order.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Control {
    MatchCase,
    WholeWord,
    Regex,
    Previous,
    Next,
    InSelection,
    Close,
}

const CONTROLS: usize = Control::Close as usize + 1;

impl Control {
    const fn id(self) -> &'static str {
        match self {
            Self::MatchCase => "find-match-case",
            Self::WholeWord => "find-whole-word",
            Self::Regex => "find-regex",
            Self::Previous => "find-previous",
            Self::Next => "find-next",
            Self::InSelection => "find-in-selection",
            Self::Close => "find-close",
        }
    }

    const fn option(self) -> Option<FindOption> {
        match self {
            Self::MatchCase => Some(FindOption::MatchCase),
            Self::WholeWord => Some(FindOption::WholeWord),
            Self::Regex => Some(FindOption::Regex),
            Self::InSelection => Some(FindOption::InSelection),
            Self::Previous | Self::Next | Self::Close => None,
        }
    }

    fn name(self) -> SharedString {
        match self {
            Self::MatchCase => t!("find-bar-match-case"),
            Self::WholeWord => t!("find-bar-whole-word"),
            Self::Regex => t!("find-bar-regex"),
            Self::Previous => t!("find-bar-previous"),
            Self::Next => t!("find-bar-next"),
            Self::InSelection => t!("find-bar-in-selection"),
            Self::Close => t!("find-bar-close"),
        }
    }

    /// The name with the keys that do the same.
    fn hint(self) -> SharedString {
        let name = self.name();
        match self {
            Self::Previous => keys::with_keys(&name, "Shift+Enter"),
            Self::Next => keys::with_keys(&name, "Enter"),
            Self::Close => keys::with_keys(&name, "Esc"),
            Self::MatchCase | Self::WholeWord | Self::Regex | Self::InSelection => {
                match self.option() {
                    Some(option) => keys::with_keys(&name, &keys::option_keys(option)),
                    None => name,
                }
            }
        }
    }
}

pub(super) struct FindBarView {
    session: WeakEntity<ShellSession>,
    bar: FindBar,
    width: f32,
    right_to_left: bool,
    input: Entity<TextInput>,
    /// The browser's text that the field last took.
    text_serial: Option<u64>,
    stops: [FocusHandle; CONTROLS],
    focus_requested: bool,
    has_keyboard: bool,
    activation: Option<(WindowId, Subscription)>,
}

impl FindBarView {
    pub(super) fn new(session: WeakEntity<ShellSession>, cx: &mut Context<Self>) -> Self {
        let view = cx.weak_entity();
        let input = cx.new(|cx| {
            let mut input = TextInput::new("find-text", "", cx);
            input.set_label_provider(|| t!("find-bar-name"), cx);
            // The text can be a pattern, and nothing here learns from it.
            input.set_policy(TextInputPolicy::search_or_command(), cx);
            drop(input.focus_handle(cx).tab_stop(true));
            input.on_change(move |_, _, cx| {
                let view = view.clone();
                cx.defer(move |cx| drop(view.update(cx, |view, cx| view.typed(cx))));
            });
            input
        });
        Self {
            session,
            bar: FindBar {
                area: Rect::default(),
                active_match: Rect::default(),
                text: String::new(),
                text_serial: 0,
                focus_serial: 0,
                options: Flags::EMPTY,
                supported: Flags::EMPTY,
                result: FindResult::None,
            },
            width: tokens::WIDTH.into(),
            right_to_left: false,
            input,
            text_serial: None,
            stops: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            focus_requested: false,
            has_keyboard: false,
            activation: None,
        }
    }

    pub(super) const fn has_keyboard(&self) -> bool {
        self.has_keyboard
    }

    pub(super) fn set_bar(
        &mut self,
        bar: FindBar,
        width: f32,
        right_to_left: bool,
        cx: &mut Context<Self>,
    ) {
        if self.text_serial.replace(bar.text_serial) != Some(bar.text_serial) {
            self.input
                .update(cx, |input, cx| input.set_value(bar.text.clone(), cx));
        }
        self.input.update(cx, |input, cx| {
            input.set_placeholder(t!("find-bar-placeholder"), cx);
        });
        self.bar = bar;
        self.width = width;
        self.right_to_left = right_to_left;
        cx.notify();
    }

    /// Takes the keyboard for the open bar.
    pub(super) fn request_focus(&mut self, cx: &mut Context<Self>) {
        self.focus_requested = true;
        cx.notify();
    }

    /// Follows the window that has just opened with the bar in it.
    pub(super) fn opened(&mut self, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        let id = window.window_handle().window_id();
        if self
            .activation
            .as_ref()
            .is_none_or(|(known, _)| *known != id)
        {
            let changed = cx.observe_window_activation(window, Self::activation_changed);
            self.activation = Some((id, changed));
        }
        self.focus_requested = false;
        if focus {
            self.focus_text(window, cx);
        }
    }

    /// The bar's window has hidden.
    pub(super) fn released(&mut self, cx: &mut Context<Self>) {
        self.focus_requested = false;
        tooltip_dismiss(cx);
        if std::mem::take(&mut self.has_keyboard) {
            act(&self.session, FindAction::Focus(false), cx);
        }
    }

    fn activation_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let active = window.is_window_active();
        if self.has_keyboard == active {
            return;
        }
        self.has_keyboard = active;
        // A press on a button gives the bar the keyboard, and it goes to the
        // text.
        if active && !self.in_field(window, cx) && !self.on_control(window) {
            self.input.focus_handle(cx).focus(window, cx);
        }
        act(&self.session, FindAction::Focus(active), cx);
        cx.notify();
    }

    fn focus_text(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.select_all(Some(window), cx));
        self.input.focus_handle(cx).focus(window, cx);
    }

    fn in_field(&self, window: &Window, cx: &Context<Self>) -> bool {
        self.input.focus_handle(cx).is_focused(window)
    }

    fn on_control(&self, window: &Window) -> bool {
        self.stops.iter().any(|stop| stop.is_focused(window))
    }

    fn query(&self, cx: &Context<Self>) -> FindQuery {
        FindQuery {
            text: self.input.read(cx).value().to_owned(),
            options: self.bar.options,
        }
    }

    fn typed(&self, cx: &mut Context<Self>) {
        drop(self.session.update(cx, |session, _| {
            session.find_history().leave();
        }));
        self.search(cx);
    }

    fn search(&self, cx: &mut Context<Self>) {
        act(&self.session, FindAction::Search(self.query(cx)), cx);
    }

    fn toggle(&mut self, option: FindOption, cx: &mut Context<Self>) {
        if self.bar.supported.has(option) {
            let on = self.bar.options.has(option);
            self.bar.options.set(option, !on);
            self.search(cx);
            cx.notify();
        }
    }

    /// Puts an earlier search in the field and searches for it.
    fn recall(&self, older: bool, window: &Window, cx: &mut Context<Self>) {
        let current = self.input.read(cx).value().to_owned();
        let found = self.session.update(cx, |session, _| {
            let history = session.find_history();
            let found = if older {
                history.older(&current)
            } else {
                history.newer()
            };
            found.map(str::to_owned)
        });
        if let Ok(Some(text)) = found {
            self.input.update(cx, |input, cx| {
                input.set_value_notifying(text, window, cx);
            });
            self.search(cx);
        }
    }

    fn run(&mut self, command: Command, window: &Window, cx: &mut Context<Self>) {
        match command {
            Command::Next { skip_visible } => {
                let query = self.query(cx);
                let action = FindAction::Next {
                    query,
                    skip_visible,
                };
                act(&self.session, action, cx);
            }
            Command::Previous => act(&self.session, FindAction::Previous(self.query(cx)), cx),
            Command::Activate => act(&self.session, FindAction::Activate, cx),
            Command::Toggle(option) => self.toggle(option, cx),
            Command::Older => self.recall(true, window, cx),
            Command::Newer => self.recall(false, window, cx),
            Command::Scroll(to) => act(&self.session, FindAction::Scroll(to), cx),
        }
    }

    fn press(&mut self, control: Control, window: &Window, cx: &mut Context<Self>) {
        let command = match control {
            Control::Previous => Command::Previous,
            Control::Next => Command::Next {
                skip_visible: false,
            },
            Control::Close => {
                act(&self.session, FindAction::Close, cx);
                return;
            }
            Control::MatchCase | Control::WholeWord | Control::Regex | Control::InSelection => {
                match control.option() {
                    Some(option) => Command::Toggle(option),
                    None => return,
                }
            }
        };
        self.run(command, window, cx);
    }

    /// Runs before the text field, which would take some of the keys itself.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.input.read(cx).is_composing() {
            return;
        }
        if let Some(command) = keys::command(event, self.in_field(window, cx)) {
            self.run(command, window, cx);
            cx.stop_propagation();
        }
    }

    /// Tab goes through the bar. Enter and Space press the focused button when
    /// they come up, so their press goes nowhere else.
    fn on_unused_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        match event.keystroke.key.as_str() {
            "tab" if modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "enter" | "space" if self.on_control(window) => {}
            _ => return,
        }
        cx.stop_propagation();
    }

    fn stop(&self, control: Control) -> FocusHandle {
        let [case, word, regex, previous, next, selection, close] = &self.stops;
        match control {
            Control::MatchCase => case,
            Control::WholeWord => word,
            Control::Regex => regex,
            Control::Previous => previous,
            Control::Next => next,
            Control::InSelection => selection,
            Control::Close => close,
        }
        .clone()
    }

    /// Shows the control's name and keys over it.
    fn hinted(&self, control: Control, element: Stateful<Div>) -> Stateful<Div> {
        element
            .on_hover(hover_tooltip(&self.session, control.id(), control.hint()))
            .on_any_mouse_down(|_, _, cx| tooltip_dismiss(cx))
    }

    fn option(&self, control: Control, theme: &Theme, cx: &Context<Self>) -> AnyElement {
        let Some(option) = control.option() else {
            return div().into_any_element();
        };
        let on = self.bar.options.has(option);
        let enabled = self.bar.supported.has(option);
        let radius = theme.corner(|corners| corners.small, tokens::TOGGLE_RADIUS);
        let (accent, accent_ink) = theme.accent_fill(theme.accent, theme.palette.overlay);
        let (fill, ink) = if on {
            (HoverFill::button(accent, radius).base(accent), accent_ink)
        } else {
            (
                HoverFill::button(theme.palette.button_hover, radius)
                    .pressed(theme.palette.button_pressed),
                theme.chrome_ink.icon,
            )
        };
        let button = div()
            .id(control.id())
            .role(Role::Button)
            .aria_label(control.name())
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .aria_disabled(!enabled)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(tokens::TOGGLE_WIDTH)
            .h(tokens::TOGGLE_HEIGHT)
            .rounded(radius)
            .cursor_default()
            .when(enabled, |button| button.child(fill))
            .when(!enabled, |button| button.opacity(tokens::DISABLED_OPACITY))
            .child(option_mark(option, ink, theme));
        let button = self.hinted(control, button);
        if !enabled {
            return button.into_any_element();
        }
        let button = button.on_click(cx.listener(move |view, _, window, cx| {
            view.press(control, window, cx);
        }));
        FocusStop::new(button, radius)
            .handle(self.stop(control))
            .into_any_element()
    }

    fn button(&self, control: Control, icon: IconRole, cx: &Context<Self>) -> Stateful<Div> {
        let steps = matches!(control, Control::Previous | Control::Next);
        let button = IconButton::new(control.id(), Icon::Role(icon), control.name())
            .size(tokens::BUTTON_SIZE)
            .icon_size(tokens::ICON_SIZE)
            .surface(IconSurface::Menu)
            .enabled(!steps || self.bar.result.has_matches())
            .focus_handle(self.stop(control))
            .on_click(cx.listener(move |view, _, window, cx| view.press(control, window, cx)));
        let hover = div().id((control.id(), 0_usize)).flex_none().child(button);
        self.hinted(control, hover)
    }

    /// What was found, and whether it's a mistake or nothing.
    fn outcome(&self) -> Option<(SharedString, bool)> {
        match self.bar.result {
            FindResult::None => None,
            FindResult::Counted { matches: 0, .. } => Some((t!("find-bar-no-results"), true)),
            FindResult::Counted { matches, active: 0 } => {
                Some((t!("find-bar-matches", count = matches), false))
            }
            FindResult::Counted { matches, active } => Some((
                t!("find-bar-position", active = active, count = matches),
                false,
            )),
            FindResult::InvalidPattern => Some((t!("find-bar-invalid-pattern"), true)),
            FindResult::NoSelection => Some((t!("find-bar-no-selection"), false)),
        }
    }

    /// The count takes room from the text only while it says something.
    fn count(&self, theme: &Theme) -> Option<Stateful<Div>> {
        let (text, wrong) = self.outcome()?;
        (self.width >= tokens::COUNT_MIN_WIDTH.as_f32()).then(|| {
            div()
                .id("find-count")
                .role(Role::Status)
                .aria_label(text.clone())
                .flex_none()
                .px(tokens::COUNT_PADDING)
                .whitespace_nowrap()
                .text_size(theme.scale_font(tokens::COUNT_SIZE))
                .text_color(if wrong {
                    error(theme)
                } else {
                    theme.palette.text_muted
                })
                .child(text)
        })
    }

    fn field(&self, theme: &Theme, window: &Window, cx: &Context<Self>) -> Div {
        let dark = theme.appearance == Appearance::Dark;
        let (fill, stroke) = if dark {
            (text_box::FILL_DARK, text_box::STROKE_DARK)
        } else {
            (text_box::FILL_LIGHT, text_box::STROKE_LIGHT)
        };
        let paint = theme.field_paint(fill, stroke);
        let wrong = self.outcome().is_some_and(|(_, wrong)| wrong);
        let border = if wrong {
            error(theme)
        } else if self.has_keyboard && self.in_field(window, cx) {
            theme.accent
        } else {
            paint.border
        };
        let mut options = Vec::new();
        if self.width >= tokens::OPTIONS_MIN_WIDTH.as_f32() {
            for control in [Control::MatchCase, Control::WholeWord, Control::Regex] {
                options.push(self.option(control, theme, cx));
            }
        }
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(tokens::GAP)
            .h(tokens::FIELD_HEIGHT)
            .pl(tokens::FIELD_PADDING)
            .pr(tokens::FIELD_GAP)
            .rounded(theme.corner(|corners| corners.field, text_box::RADIUS))
            .border_1()
            .border_color(border)
            .bg(paint.rest)
            .child(div().flex_1().min_w_0().h_full().child(self.input.clone()))
            .children(self.count(theme))
            .children(options)
    }
}

fn error(theme: &Theme) -> gpui::Rgba {
    if theme.system.high_contrast {
        theme.palette.text
    } else if theme.appearance == Appearance::Dark {
        tokens::ERROR_DARK
    } else {
        tokens::ERROR_LIGHT
    }
}

/// How an option is drawn on its button.
fn option_mark(option: FindOption, ink: gpui::Rgba, theme: &Theme) -> AnyElement {
    let text = match option {
        FindOption::MatchCase => "Aa",
        FindOption::WholeWord => "ab",
        FindOption::Regex => ".*",
        FindOption::InSelection => {
            return IconView::new(Icon::Standalone("find-selection"))
                .size(tokens::ICON_SIZE)
                .color(ink)
                .into_any_element();
        }
    };
    div()
        .relative()
        .text_size(theme.scale_font(tokens::TOGGLE_TEXT_SIZE))
        .line_height(gpui::relative(1.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(ink)
        .when(option == FindOption::WholeWord, |mark| {
            mark.border_b(tokens::TOGGLE_UNDERLINE).border_color(ink)
        })
        .child(text)
        .into_any_element()
}

impl Render for FindBarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.focus_requested) {
            if let Some(session) = self.session.upgrade() {
                let host = Rc::clone(session.read(cx).host());
                host.focus_resting_popup(window);
            }
            self.focus_text(window, cx);
        }
        let theme = cx.theme().clone();
        let in_selection = (self.width >= tokens::OPTIONS_MIN_WIDTH.as_f32()).then(|| {
            div().flex().flex_none().px(px(1.0)).child(self.option(
                Control::InSelection,
                &theme,
                cx,
            ))
        });
        div()
            .id("find-bar")
            .role(Role::Search)
            .aria_label(t!("find-bar-name"))
            .size_full()
            .flex()
            .items_center()
            .when(self.right_to_left, Styled::flex_row_reverse)
            .gap(tokens::GAP)
            .px(tokens::PADDING)
            .font_family(theme.typography.family.clone())
            .text_size(theme.scale_font(theme.typography.size))
            .text_color(theme.palette.text)
            .capture_key_down(cx.listener(Self::on_key))
            .on_key_down(cx.listener(Self::on_unused_key))
            // The text keeps the keyboard when a press lands between controls.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .child(self.field(&theme, window, cx))
            .child(self.button(Control::Previous, IconRole::ArrowUp, cx))
            .child(self.button(Control::Next, IconRole::ArrowDown, cx))
            .children(in_selection)
            .child(self.button(Control::Close, IconRole::Close, cx))
    }
}
