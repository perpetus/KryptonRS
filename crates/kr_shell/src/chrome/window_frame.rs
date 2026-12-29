//! The frame of a window that Krypton opens on its own, such as Settings: the
//! strip that moves it, its buttons and, where the system leaves them to the
//! interface, its shadow, corners and resize edges.

use std::{cell::Cell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, BoxShadow, Corners, CursorStyle, Decorations, Div, IntoElement, MouseButton,
    Pixels, RenderOnce, ResizeEdge, Rgba, Tiling, Window, WindowControlArea, WindowDecorations,
    div, hsla, point, px,
};
use kr_core::{metrics::look::ChromeMetrics, model::window::WindowCommand};
use kr_ui::{ActiveTheme as _, Theme, color::with_opacity, look::CaptionShape};

use super::window_corners::window_radius;
use crate::{
    appearance_sync::look_metrics,
    header::{
        drawn_captions::{lit_together, separate_button},
        window_buttons::{ButtonLook, WindowButton, window_buttons},
    },
};

/// Room around the window for its shadow. The resize edges lie in it.
const SHADOW_ROOM: Pixels = px(20.0);
/// How far outside the window a press still resizes it.
const GRIP: Pixels = px(10.0);
/// How far a corner's grip reaches along both of its edges.
const CORNER_GRIP: Pixels = px(18.0);

/// The decorations to ask for when such a window opens. Linux leaves the
/// frame to the interface, so that it follows the look on every desktop.
pub(crate) const fn decorations() -> Option<WindowDecorations> {
    if cfg!(target_os = "linux") {
        Some(WindowDecorations::Client)
    } else {
        None
    }
}

/// Who draws the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    /// The system draws a title bar above the content.
    System,
    /// The system draws its buttons over the content.
    Overlaid,
    /// The interface draws the buttons. The system does the rest.
    Shared,
    /// The interface draws all of it, except along edges that touch the
    /// screen's or another window's.
    Interface(Tiling),
}

type Press = Rc<dyn Fn(&mut Window, &mut App)>;

/// Which buttons the window has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FrameButtons {
    Close,
    All,
}

/// The parts of a window's frame that its content makes room for.
#[derive(Clone, Copy)]
pub(crate) struct WindowFrame {
    owner: Owner,
    metrics: &'static ChromeMetrics,
    /// The strip at the content's top that moves the window. Zero below a
    /// title bar of the system.
    pub strip: Pixels,
    /// Whether the buttons lie at the left end of the strip.
    pub leading: bool,
}

impl WindowFrame {
    /// The frame of a window whose content reaches into the title bar's place.
    pub(crate) fn seamless(window: &Window, theme: &Theme) -> Self {
        let system = if cfg!(target_os = "macos") {
            Owner::Overlaid
        } else {
            Owner::Shared
        };
        Self::resolve(system, window, theme)
    }

    /// The frame of a window with a title bar of its own.
    pub(crate) fn titled(window: &Window, theme: &Theme) -> Self {
        Self::resolve(Owner::System, window, theme)
    }

    /// `system` is what Windows and macOS do for the window.
    fn resolve(system: Owner, window: &Window, theme: &Theme) -> Self {
        let owner = if cfg!(any(target_os = "windows", target_os = "macos")) {
            system
        } else {
            match window.window_decorations() {
                Decorations::Server => Owner::System,
                Decorations::Client { tiling } => Owner::Interface(tiling),
            }
        };
        let metrics = look_metrics(theme.look);
        Self {
            owner,
            metrics,
            strip: match owner {
                Owner::System => px(0.0),
                Owner::Overlaid | Owner::Shared | Owner::Interface(_) => {
                    theme.sizes.settings.title_bar_height
                }
            },
            leading: match owner {
                Owner::System => false,
                Owner::Overlaid => true,
                Owner::Shared | Owner::Interface(_) => metrics.captions_leading,
            },
        }
    }

    /// The width that the window's content gets.
    pub(crate) fn content_width(&self, window: &Window) -> Pixels {
        let width = window.viewport_size().width;
        match self.owner {
            Owner::Interface(tiling) => width - room(tiling.left) - room(tiling.right),
            Owner::System | Owner::Overlaid | Owner::Shared => width,
        }
    }

    const fn draws_buttons(self) -> bool {
        matches!(self.owner, Owner::Shared | Owner::Interface(_))
    }
}

const fn room(tiled: bool) -> Pixels {
    if tiled { px(0.0) } else { SHADOW_ROOM }
}

/// The strip that moves the window, from `left` to the window's right edge.
#[derive(IntoElement)]
pub(crate) struct TitleStrip {
    frame: WindowFrame,
    left: Pixels,
}

impl TitleStrip {
    pub(crate) const fn new(frame: WindowFrame, left: Pixels) -> Self {
        Self { frame, left }
    }
}

impl RenderOnce for TitleStrip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pressed = window
            .use_keyed_state("title-strip-press", cx, |_, _| Rc::new(Cell::new(false)))
            .read(cx)
            .clone();
        let (down, up, moving) = (Rc::clone(&pressed), Rc::clone(&pressed), pressed);
        div()
            .id("title-strip")
            .absolute()
            .top_0()
            .left(self.left)
            .right_0()
            .h(self.frame.strip)
            .map(|el| {
                if cfg!(target_os = "windows") {
                    return el.window_control_area(WindowControlArea::Drag);
                }
                el.on_mouse_down(MouseButton::Left, move |_, _, _| down.set(true))
                    .on_mouse_up(MouseButton::Left, move |_, _, _| up.set(false))
                    .on_mouse_move(move |event, window, _| {
                        if moving.take() && event.pressed_button == Some(MouseButton::Left) {
                            window.start_window_move();
                        }
                    })
                    .on_mouse_down(MouseButton::Right, |event, window, _| {
                        window.show_window_menu(event.position);
                    })
                    .on_click(|event, window, _| {
                        if event.click_count() != 2 {
                        } else if cfg!(target_os = "macos") {
                            window.titlebar_double_click();
                        } else {
                            window.zoom_window();
                        }
                    })
            })
    }
}

/// The window's buttons, at their end of the strip. Draws nothing where the
/// system has its own.
#[derive(IntoElement)]
pub(crate) struct CaptionButtons {
    frame: WindowFrame,
    buttons: FrameButtons,
    ink: Rgba,
    close: Press,
}

impl CaptionButtons {
    pub(crate) fn new(
        frame: WindowFrame,
        buttons: FrameButtons,
        ink: Rgba,
        close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            frame,
            buttons,
            ink,
            close: Rc::new(close),
        }
    }

    /// What a press does. Windows acts on the button's area by itself.
    fn press(&self, command: WindowCommand) -> impl Fn(&mut Window, &mut App) + 'static {
        let close = Rc::clone(&self.close);
        move |window, cx| match command {
            _ if cfg!(target_os = "windows") => {}
            WindowCommand::Minimize => window.minimize_window(),
            WindowCommand::ToggleMaximize => window.zoom_window(),
            WindowCommand::Close => close(window, cx),
        }
    }

    fn button(&self, button: &WindowButton, active: bool, theme: &Theme) -> AnyElement {
        let metrics = self.frame.metrics;
        let area = match button.command {
            WindowCommand::Minimize => WindowControlArea::Min,
            WindowCommand::ToggleMaximize => WindowControlArea::Max,
            WindowCommand::Close => WindowControlArea::Close,
        };
        let press = self.press(button.command);
        match theme.look.style() {
            None => {
                let look = ButtonLook {
                    ink: self.ink,
                    hover: with_opacity(self.ink, 0.10),
                    pressed: with_opacity(self.ink, 0.06),
                    height: self.frame.strip,
                };
                button.render(look, None, press, theme)
            }
            Some(style) => separate_button(button, &style.captions, self.ink, active, press, theme)
                .w(px(metrics.caption_button_width))
                .h(self.frame.strip),
        }
        .window_control_area(area)
        .into_any_element()
    }

    /// The grey dot of a button that a window with coloured dots doesn't have.
    fn missing(&self, theme: &Theme) -> Option<AnyElement> {
        let sizes = &theme.look.style()?.captions;
        let CaptionShape::Dots { inactive, .. } = sizes.shape else {
            return None;
        };
        let dot = div()
            .size(sizes.button)
            .rounded_full()
            .bg(with_opacity(self.ink, inactive));
        let cell = div()
            .w(px(self.frame.metrics.caption_button_width))
            .h(self.frame.strip)
            .flex()
            .items_center()
            .justify_center();
        Some(cell.child(dot).into_any_element())
    }
}

/// The strip and the buttons of a window with a title bar of its own, over
/// content that starts below [`WindowFrame::strip`]. Nothing where the system
/// draws them.
pub(crate) fn title_bar(
    frame: WindowFrame,
    ink: Rgba,
    close: impl Fn(&mut Window, &mut App) + 'static,
) -> Option<AnyElement> {
    let buttons = CaptionButtons::new(frame, FrameButtons::All, ink, close);
    matches!(frame.owner, Owner::Interface(_)).then(|| {
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(frame.strip)
            .child(TitleStrip::new(frame, px(0.0)))
            .child(buttons)
            .into_any_element()
    })
}

impl RenderOnce for CaptionButtons {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let active = window.is_window_active();
        let ids = ["frame-minimize", "frame-maximize", "frame-close"];
        let [minimize, toggle, close] = window_buttons(ids, window.is_maximized());
        let mut buttons = Vec::with_capacity(3);
        if self.frame.draws_buttons() {
            for button in [&minimize, &toggle, &close] {
                if self.buttons == FrameButtons::All || button.command == WindowCommand::Close {
                    buttons.push(self.button(button, active, theme));
                } else {
                    buttons.extend(self.missing(theme));
                }
            }
        }
        if self.frame.leading {
            // Close, minimize, maximize.
            buttons.rotate_right(1);
        }
        let edge = px(self.frame.metrics.caption_edge);
        // The strip lies under the buttons too, and the first area under the
        // pointer decides what Windows does with a press.
        lit_together(div())
            .occlude()
            .absolute()
            .top_0()
            .flex()
            .map(|el| {
                if self.frame.leading {
                    el.left(edge)
                } else {
                    el.right(edge)
                }
            })
            .children(buttons)
    }
}

/// The window's content inside its frame. Returns it alone where the system
/// draws the frame.
pub(crate) fn framed(
    frame: WindowFrame,
    content: AnyElement,
    window: &mut Window,
    theme: &Theme,
) -> AnyElement {
    let Owner::Interface(tiling) = frame.owner else {
        return content;
    };
    window.set_client_inset(SHADOW_ROOM);
    let radius = window_radius(theme);
    let square_if = |tiled: bool| if tiled { px(0.0) } else { radius };
    let corners = Corners {
        top_left: square_if(tiling.top || tiling.left),
        top_right: square_if(tiling.top || tiling.right),
        bottom_right: square_if(tiling.bottom || tiling.right),
        bottom_left: square_if(tiling.bottom || tiling.left),
    };
    window.set_client_corner_radii(corners);
    let rounded = |el: Div| {
        el.rounded_tl(corners.top_left)
            .rounded_tr(corners.top_right)
            .rounded_br(corners.bottom_right)
            .rounded_bl(corners.bottom_left)
    };
    let outline = if theme.system.high_contrast {
        theme.palette.text
    } else {
        with_opacity(theme.palette.text, 0.12)
    };
    let tiled = tiling.top || tiling.left || tiling.right || tiling.bottom;
    let body = rounded(div())
        .relative()
        .size_full()
        .when(!tiled, |el| el.shadow(shadow(window.is_window_active())))
        .child(rounded(div()).size_full().overflow_hidden().child(content))
        .when(!tiled, |el| {
            el.child(
                rounded(div())
                    .absolute()
                    .inset_0()
                    .border_1()
                    .border_color(outline),
            )
        });
    div()
        .relative()
        .size_full()
        .pt(room(tiling.top))
        .pr(room(tiling.right))
        .pb(room(tiling.bottom))
        .pl(room(tiling.left))
        .children(grips(tiling))
        // The window covers the inner parts of the corners' grips.
        .child(body.occlude())
        .into_any_element()
}

/// A soft shadow that stays inside [`SHADOW_ROOM`], lighter while another
/// window is active.
fn shadow(active: bool) -> Vec<BoxShadow> {
    let layer = |alpha: f32, blur: f32, spread: f32| BoxShadow {
        color: hsla(0.0, 0.0, 0.0, alpha),
        offset: point(px(0.0), px(0.0)),
        // GPUI's blur radius is the Gaussian sigma, half of a CSS blur.
        blur_radius: px(blur / 2.0),
        spread_radius: px(spread),
        inset: false,
    };
    if active {
        vec![layer(0.15, 14.0, 5.0), layer(0.10, 5.0, 2.0)]
    } else {
        vec![layer(0.08, 10.0, 5.0)]
    }
}

/// The resize edges, just outside the window's own.
fn grips(tiling: Tiling) -> impl Iterator<Item = AnyElement> {
    let edges = [
        (ResizeEdge::Top, tiling.top),
        (ResizeEdge::Right, tiling.right),
        (ResizeEdge::Bottom, tiling.bottom),
        (ResizeEdge::Left, tiling.left),
        (ResizeEdge::TopLeft, tiling.top || tiling.left),
        (ResizeEdge::TopRight, tiling.top || tiling.right),
        (ResizeEdge::BottomRight, tiling.bottom || tiling.right),
        (ResizeEdge::BottomLeft, tiling.bottom || tiling.left),
    ];
    edges
        .into_iter()
        .filter(|(_, tiled)| !tiled)
        .map(|(edge, _)| grip(edge))
}

fn grip(edge: ResizeEdge) -> AnyElement {
    let near = SHADOW_ROOM - GRIP;
    let along = SHADOW_ROOM + CORNER_GRIP;
    let corner = GRIP + CORNER_GRIP;
    let el = div().absolute();
    let (el, cursor) = match edge {
        ResizeEdge::Top => (
            el.top(near).left(along).right(along).h(GRIP),
            CursorStyle::ResizeUpDown,
        ),
        ResizeEdge::Bottom => (
            el.bottom(near).left(along).right(along).h(GRIP),
            CursorStyle::ResizeUpDown,
        ),
        ResizeEdge::Left => (
            el.left(near).top(along).bottom(along).w(GRIP),
            CursorStyle::ResizeLeftRight,
        ),
        ResizeEdge::Right => (
            el.right(near).top(along).bottom(along).w(GRIP),
            CursorStyle::ResizeLeftRight,
        ),
        ResizeEdge::TopLeft => (
            el.top(near).left(near).size(corner),
            CursorStyle::ResizeUpLeftDownRight,
        ),
        ResizeEdge::BottomRight => (
            el.bottom(near).right(near).size(corner),
            CursorStyle::ResizeUpLeftDownRight,
        ),
        ResizeEdge::TopRight => (
            el.top(near).right(near).size(corner),
            CursorStyle::ResizeUpRightDownLeft,
        ),
        ResizeEdge::BottomLeft => (
            el.bottom(near).left(near).size(corner),
            CursorStyle::ResizeUpRightDownLeft,
        ),
    };
    el.cursor(cursor)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.start_window_resize(edge);
        })
        .into_any_element()
}
