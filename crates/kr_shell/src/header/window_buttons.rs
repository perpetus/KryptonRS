//! Minimize, maximize and close where the chrome draws them itself: in the
//! quick window, in a toolbar that joins the page and in a floating one
//! (`chrome_header.cpp:201-215, 528-612`).

use std::{cell::RefCell, rc::Rc};

use gpui::prelude::*;
use gpui::{App, Div, Pixels, Rgba, Role, SharedString, Stateful, WeakEntity, Window, div, px};
use kr_core::{
    layout::shell_layout::ShellLayout,
    model::window::{WindowCommand, WindowFlag},
};
use kr_i18n::t;
use kr_ui::{
    FocusStop, Theme,
    tokens::chrome::{CAPTION, COMPACT},
};

use super::{ToolbarColors, drawn_captions::symbol};
use crate::{
    ShellSession,
    chrome::caption_controls::{CaptionControlsCollector, window_button_probe},
};

const MINIMIZE: &str = "\u{E921}";
const MAXIMIZE: &str = "\u{E922}";
const RESTORE: &str = "\u{E923}";
const CLOSE: &str = "\u{E8BB}";

pub(crate) struct WindowButton {
    pub id: &'static str,
    pub label: SharedString,
    glyph: &'static str,
    /// The drawing's name, without the set it comes from.
    pub icon: &'static str,
    pub command: WindowCommand,
}

/// How a bar draws its buttons. Close brings its own fills.
#[derive(Clone, Copy)]
pub(crate) struct ButtonLook {
    pub ink: Rgba,
    pub hover: Rgba,
    pub pressed: Rgba,
    pub height: Pixels,
}

/// Minimize, maximize or restore, and close.
pub(crate) fn window_buttons(ids: [&'static str; 3], maximized: bool) -> [WindowButton; 3] {
    let [minimize, toggle, close] = ids;
    let (toggle_glyph, toggle_icon, toggle_label) = if maximized {
        (RESTORE, "window-restore", t!("window-restore"))
    } else {
        (MAXIMIZE, "window-maximize", t!("window-maximize"))
    };
    [
        WindowButton {
            id: minimize,
            label: t!("window-minimize"),
            glyph: MINIMIZE,
            icon: "window-minimize",
            command: WindowCommand::Minimize,
        },
        WindowButton {
            id: toggle,
            label: toggle_label,
            glyph: toggle_glyph,
            icon: toggle_icon,
            command: WindowCommand::ToggleMaximize,
        },
        WindowButton {
            id: close,
            label: t!("window-close-window"),
            glyph: CLOSE,
            icon: "window-close",
            command: WindowCommand::Close,
        },
    ]
}

/// Sends `command` to the browser's window.
pub(super) fn send(
    command: WindowCommand,
    session: &WeakEntity<ShellSession>,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let session = session.clone();
    move |_, cx| {
        crate::session::commands::request(
            &session,
            kr_core::command::UiCommand::Window(command),
            kr_core::command::CommandOrigin::User,
            cx,
        );
    }
}

impl WindowButton {
    /// `held` is set while the system reports the pointer on the button, and
    /// says whether it is pressed. The button follows its own pointer events
    /// otherwise.
    pub(crate) fn render(
        &self,
        look: ButtonLook,
        held: Option<bool>,
        press: impl Fn(&mut Window, &mut App) + 'static,
        theme: &Theme,
    ) -> Stateful<Div> {
        let (id, glyph) = (self.id, self.glyph);
        let close = self.command == WindowCommand::Close && !theme.system.high_contrast;
        let (hover, pressed) = if close {
            (CAPTION.close_hover, CAPTION.close_pressed)
        } else {
            (look.hover, look.pressed)
        };
        let mark = |color: Rgba| {
            let mark = div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center();
            // Only Windows has the font with these glyphs.
            if cfg!(target_os = "windows") {
                mark.font_family(theme.typography.icon_family.clone())
                    .text_size(CAPTION.glyph_size)
                    .line_height(CAPTION.glyph_size)
                    .text_color(color)
                    .child(glyph)
            } else {
                mark.child(symbol(self, "thin", CAPTION.glyph_size).text_color(color))
            }
        };
        let ink = if close && held.is_some() {
            CAPTION.close_glyph_hover
        } else {
            look.ink
        };
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(self.label.clone())
            .relative()
            .flex_none()
            .w(CAPTION.button_width)
            .h(look.height)
            .group(id)
            .when_some(held, |el, down| el.bg(if down { pressed } else { hover }))
            .hover(move |el| el.bg(hover))
            .active(move |el| el.bg(pressed))
            .on_click(move |_, window, cx| press(window, cx))
            .child(mark(ink).when(close, |el| el.group_hover(id, |el| el.opacity(0.0))))
            .when(close, |el| {
                el.child(
                    mark(CAPTION.close_glyph_hover)
                        .opacity(0.0)
                        .group_hover(id, |el| el.opacity(1.0)),
                )
            })
    }
}

/// The room the buttons take in a toolbar that joins the page or floats over it.
pub(super) fn joined_width(layout: &ShellLayout) -> f32 {
    if layout.joined_captions {
        3.0 * f32::from(CAPTION.button_width)
    } else {
        0.0
    }
}

/// The buttons of a toolbar that joins the page or floats over it. The system
/// owns their input, so Snap Layouts opens from maximize; the shell hears where
/// the pointer is.
/// `neutral` colours them over a sidebar docked on the right.
pub(super) fn joined_buttons(
    owner: &WeakEntity<ShellSession>,
    session: Option<&ShellSession>,
    layout: &ShellLayout,
    colors: ToolbarColors,
    neutral: ToolbarColors,
    collector: &Rc<RefCell<CaptionControlsCollector>>,
    theme: &Theme,
) -> Div {
    let floating = layout.toolbar_overlays;
    let over_sidebar =
        !floating && layout.sidebar_on_right && layout.sidebar_visible && !layout.sidebar_overlays;
    let colors = if over_sidebar { neutral } else { colors };
    let look = ButtonLook {
        ink: colors.icon,
        hover: colors.hover,
        pressed: colors.pressed,
        height: px(layout.toolbar_controls.height.max(0.0)),
    };
    let maximized =
        session.is_some_and(|session| session.window_state().flags.has(WindowFlag::Maximized));
    let pointer = session.and_then(ShellSession::window_button_pointer);
    let radius = if floating {
        theme.resolve_radius(COMPACT.radius)
    } else {
        px(layout.card_radius)
    };
    let ids = ["joined-minimize", "joined-maximize", "joined-close"];
    let buttons = window_buttons(ids, maximized)
        .into_iter()
        .enumerate()
        .map(|(index, button)| {
            let held = pointer
                .filter(|pointer| pointer.button == index)
                .map(|pointer| pointer.pressed);
            let corner = button.command == WindowCommand::Close && !over_sidebar;
            button
                .render(look, held, send(button.command, owner), theme)
                .when(corner, |el| el.rounded_tr(radius))
                .when(corner && floating, |el| el.rounded_br(radius))
                .child(window_button_probe(Rc::clone(collector), index))
        })
        .map(|button| FocusStop::new(button, px(0.0)).inset());
    div().flex_none().flex().children(buttons)
}
