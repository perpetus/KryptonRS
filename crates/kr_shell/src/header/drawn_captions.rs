//! The window buttons in the look's own style, in whichever bar the layout
//! puts them.

use gpui::prelude::*;
use gpui::{App, Div, Pixels, Rgba, Role, SharedString, Stateful, Window, div, px, svg};
use kr_core::{
    core::geometry::Rect,
    layout::drawn_captions::CaptionHome,
    model::window::{WindowCommand, WindowFlag},
};
use kr_ui::{
    FocusStop, Theme,
    color::{accent_ink, mix, opaque, with_opacity},
    look::{CaptionShape, CaptionSizes},
};

use super::{
    ToolbarColors,
    window_buttons::{ButtonLook, WindowButton, send, window_buttons},
};
use crate::ShellSession;

/// Pointing at one of the Mac look's buttons lights all three.
const GROUP: &str = "window-buttons";

/// The disc and the symbol of one button.
struct Paint {
    rest: Rgba,
    hover: Rgba,
    pressed: Rgba,
    symbol: Rgba,
    symbol_hover: Rgba,
    /// The whole button's opacity.
    opacity: f32,
    icons: &'static str,
    lights_together: bool,
}

/// The buttons, if `home` holds them. `surface` is the bar's own place in the
/// window.
pub(crate) fn render(
    home: CaptionHome,
    surface: Rect,
    session: &ShellSession,
    colors: ToolbarColors,
    theme: &Theme,
) -> Option<Div> {
    let layout = session.layout();
    let captions = layout.captions;
    if captions.home != home {
        return None;
    }
    let flags = session.window_state().flags;
    let active = flags.has(WindowFlag::Active);
    let ids = ["window-minimize", "window-maximize", "window-close"];
    let drawn = window_buttons(ids, flags.has(WindowFlag::Maximized));
    let pointer = session.window_button_pointer();
    let browser = session.browser();
    let height = px(captions.bounds.height);
    let width = px(captions.bounds.width / 3.0);
    let buttons = captions.set.buttons.map(|command| {
        let index = command as usize;
        let held = pointer
            .filter(|pointer| pointer.button == index)
            .map(|pointer| pointer.pressed);
        drawn.get(index).map(|button| {
            let button = match theme.look.style() {
                None => button.render(
                    ButtonLook {
                        ink: colors.icon,
                        hover: colors.hover,
                        pressed: colors.pressed,
                        height,
                    },
                    held,
                    send(command, browser),
                    theme,
                ),
                Some(style) => {
                    let paint =
                        Paint::resolve(&style.captions, command, colors.icon, active, theme);
                    paint
                        .button(
                            button,
                            &style.captions,
                            held,
                            pointer.is_some(),
                            send(command, browser),
                        )
                        .w(width)
                        .h(height)
                }
            };
            FocusStop::new(button, px(0.0)).inset()
        })
    });
    Some(
        div()
            .absolute()
            .left(px(captions.bounds.x - surface.x))
            .top(px(captions.bounds.y - surface.y))
            .h(height)
            .flex()
            .group(GROUP)
            .children(buttons.into_iter().flatten()),
    )
}

/// One button of a window that isn't the browser's.
pub(crate) fn separate_button(
    button: &WindowButton,
    sizes: &CaptionSizes,
    ink: Rgba,
    active: bool,
    press: impl Fn(&mut Window, &mut App) + 'static,
    theme: &Theme,
) -> Stateful<Div> {
    Paint::resolve(sizes, button.command, ink, active, theme)
        .button(button, sizes, None, false, press)
}

/// Lights the buttons inside together, where the look does that.
pub(crate) fn lit_together(row: Div) -> Div {
    row.group(GROUP)
}

impl Paint {
    fn resolve(
        sizes: &CaptionSizes,
        command: WindowCommand,
        icon: Rgba,
        active: bool,
        theme: &Theme,
    ) -> Self {
        let ink = opaque(icon);
        let clear = with_opacity(ink, 0.0);
        let closes = command == WindowCommand::Close;
        match sizes.shape {
            // The system's colours alone, without a look's fills.
            _ if theme.system.high_contrast => Self {
                rest: clear,
                hover: ink,
                pressed: ink,
                symbol: ink,
                symbol_hover: accent_ink(ink),
                opacity: 1.0,
                icons: "bold",
                lights_together: false,
            },
            CaptionShape::Filled {
                rest,
                hover,
                pressed,
                inactive,
            } => Self {
                rest: with_opacity(ink, rest),
                hover: with_opacity(ink, hover),
                pressed: with_opacity(ink, pressed),
                symbol: icon,
                symbol_hover: icon,
                opacity: if active { 1.0 } else { inactive },
                icons: "bold",
                lights_together: false,
            },
            CaptionShape::Dots {
                close,
                minimize,
                maximize,
                symbol,
                inactive,
            } => {
                let dot = match command {
                    WindowCommand::Close => close,
                    WindowCommand::Minimize => minimize,
                    WindowCommand::ToggleMaximize => maximize,
                };
                Self {
                    rest: if active {
                        dot
                    } else {
                        with_opacity(ink, inactive)
                    },
                    hover: dot,
                    pressed: mix(dot, opaque(symbol), symbol.a / 3.0),
                    symbol: with_opacity(symbol, 0.0),
                    symbol_hover: symbol,
                    opacity: 1.0,
                    icons: "dot",
                    lights_together: true,
                }
            }
            CaptionShape::Plain { close, pressed } => {
                let disc = if closes { close } else { ink };
                Self {
                    rest: clear,
                    hover: disc,
                    pressed: with_opacity(disc, pressed),
                    symbol: ink,
                    symbol_hover: accent_ink(disc),
                    opacity: 1.0,
                    icons: "line",
                    lights_together: false,
                }
            }
        }
    }

    /// `held` is set while the system reports the pointer on this button, and
    /// `near` while it reports it on any.
    fn button(
        &self,
        button: &WindowButton,
        sizes: &CaptionSizes,
        held: Option<bool>,
        near: bool,
        press: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        let (hover, pressed, symbol_hover) = (self.hover, self.pressed, self.symbol_hover);
        let id = button.id;
        let lit = held.is_some() || (near && self.lights_together);
        let hovers = if self.lights_together { GROUP } else { id };
        let fill = match held {
            Some(true) => pressed,
            _ if lit => hover,
            _ => self.rest,
        };
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(button.label.clone())
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .group(id)
            .opacity(self.opacity)
            .on_click(move |_, window, cx| press(window, cx))
            .child(
                div()
                    .id("disc")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(sizes.button)
                    .rounded_full()
                    .bg(fill)
                    .group_hover(hovers, move |el| el.bg(hover))
                    .group_active(id, move |el| el.bg(pressed))
                    .child(
                        symbol(button, self.icons, sizes.icon)
                            .text_color(if lit { symbol_hover } else { self.symbol })
                            .group_hover(hovers, move |el| el.text_color(symbol_hover)),
                    ),
            )
    }
}

/// A button's drawing in one of the sets in `assets/icons/window-*.svg`.
pub(super) fn symbol(button: &WindowButton, set: &str, size: Pixels) -> gpui::Svg {
    let path = SharedString::from(format!("icons/{}-{set}.svg", button.icon));
    svg().path(path).flex_none().size(size)
}
