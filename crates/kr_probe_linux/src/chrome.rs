use std::num::NonZeroIsize;

use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Entity, MouseButton, Pixels, Point, Window, WindowBounds, WindowHandle,
    WindowKind, WindowOptions, div, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, rgb, size,
};
use gpui_platform::{WaylandHost, WaylandKeyboardOwner};
use kr_i18n::t;

pub const SIDEBAR_WIDTH: i32 = 208;
pub const TOOLBAR_HEIGHT: i32 = 68;
pub const INITIAL_WIDTH: i32 = 832;
pub const INITIAL_HEIGHT: i32 = 560;

const CHROME_SURFACE: u32 = 0x192237;
const CHROME_TEXT: u32 = 0xe3e9f5;
const CHROME_HOVER: u32 = 0x3a506f;
const CHROME_PRESSED: u32 = 0x34516f;

pub struct Chrome {
    toolbar: Option<Toolbar>,
    pressed: bool,
}

struct Toolbar {
    keyboard: Option<(WaylandHost, NonZeroIsize)>,
    editor: Entity<kr_ui::TextInput>,
    menu: Option<WindowHandle<Menu>>,
}

impl Render for Chrome {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(toolbar) = &self.toolbar {
            let editor = toolbar.editor.clone();
            return div()
                .size_full()
                .flex()
                .items_center()
                .gap_2()
                .p_2()
                .bg(rgb(CHROME_SURFACE))
                .text_color(rgb(CHROME_TEXT))
                .child(t!("probe-linux-toolbar"))
                .child(div().w(px(220.)).child(editor).capture_any_mouse_down(
                    cx.listener(|chrome, _, window, _| chrome.request_keys(window, true)),
                ))
                .child(
                    div()
                        .id("probe-page-keys")
                        .p_2()
                        .hover(|style| style.bg(rgb(CHROME_HOVER)))
                        .on_click(
                            cx.listener(|chrome, _, window, _| chrome.request_keys(window, false)),
                        )
                        .child(t!("probe-linux-page-keys")),
                )
                .child(
                    div()
                        .id("probe-menu")
                        .p_2()
                        .hover(|style| style.bg(rgb(CHROME_HOVER)))
                        .on_mouse_down(MouseButton::Left, cx.listener(Chrome::open_menu))
                        .child(t!("probe-linux-menu")),
                )
                .into_any_element();
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(if self.pressed {
                CHROME_PRESSED
            } else {
                CHROME_SURFACE
            }))
            .text_color(rgb(CHROME_TEXT))
            .p_3()
            .gap_2()
            .child(
                div()
                    .id("probe-chrome-title")
                    .p_2()
                    .rounded_md()
                    .hover(|style| style.bg(rgb(CHROME_HOVER)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|state, _, _, cx| {
                            state.pressed = !state.pressed;
                            cx.notify();
                        }),
                    )
                    .child(t!("probe-linux-sidebar")),
            )
            .child(
                div()
                    .id("probe-chrome-scroll")
                    .overflow_y_scroll()
                    .flex_1()
                    .children(
                        (1..30).map(|row| div().p_2().child(t!("probe-linux-row", row = row))),
                    ),
            )
            .into_any_element()
    }
}

impl Chrome {
    fn request_keys(&self, window: &Window, chrome: bool) {
        let Some((host, parent)) = self
            .toolbar
            .as_ref()
            .and_then(|toolbar| toolbar.keyboard.as_ref())
        else {
            return;
        };
        let owner = if chrome {
            WaylandKeyboardOwner::Chrome {
                window: window.window_handle(),
                text_input: true,
            }
        } else {
            WaylandKeyboardOwner::Page
        };
        if let Err(error) = host.set_keyboard_owner(*parent, owner) {
            log::error!("probe: could not route keyboard ownership: {error}");
        }
    }

    fn open_menu(
        &mut self,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(toolbar) = self.toolbar.as_mut() else {
            return;
        };
        show_menu(&mut toolbar.menu, event, window, cx, true);
    }
}

struct Menu {
    root: bool,
    submenu: Option<WindowHandle<Menu>>,
}

impl Render for Menu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .p_2()
            .gap_2()
            .bg(rgb(CHROME_HOVER))
            .text_color(rgb(CHROME_TEXT))
            .when(self.root, |menu| {
                menu.child(
                    div()
                        .id("probe-submenu")
                        .p_2()
                        .hover(|style| style.bg(rgb(CHROME_PRESSED)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|menu, event, window, cx| {
                                show_menu(&mut menu.submenu, event, window, cx, false);
                            }),
                        )
                        .child(t!("probe-linux-submenu")),
                )
            })
            .child(
                div()
                    .id("probe-close")
                    .p_2()
                    .hover(|style| style.bg(rgb(CHROME_PRESSED)))
                    .on_click(|_, window, _| window.hide_anchored_popup())
                    .child(t!("probe-linux-close")),
            )
    }
}

fn show_menu(
    retained: &mut Option<WindowHandle<Menu>>,
    event: &gpui::MouseDownEvent,
    parent: &Window,
    cx: &mut App,
    root: bool,
) {
    let options = PopupOptions {
        parent: parent.window_handle(),
        anchor_rect: Bounds::new(event.position, size(px(1.), px(1.))),
        anchor: PopupAnchor::BottomRight,
        gravity: PopupGravity::BottomRight,
        constraint_adjustment: PopupConstraintAdjustment::all(),
        offset: point(px(0.), px(8.)),
        grab: std::env::var_os("KR_PROBE_POPUP_GRAB").is_some(),
    };
    let extent = size(px(200.), px(if root { 100. } else { 54. }));
    if let Some(window) = retained
        && window
            .update(cx, |_, window, _| {
                window.show_anchored_popup(&options, extent, true)
            })
            .is_ok()
    {
        return;
    }
    let window = cx.open_window_now(
        WindowOptions {
            kind: WindowKind::AnchoredPopup(options),
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                Point::default(),
                extent,
            ))),
            ..WindowOptions::default()
        },
        |window, cx| {
            window.set_anchored_popup_hit_bounds(Some(Bounds::new(Point::default(), extent)));
            cx.new(|_| Menu {
                root,
                submenu: None,
            })
        },
    );
    match window {
        Ok(window) => *retained = Some(window),
        Err(error) => log::error!("probe: could not open anchored popup: {error}"),
    }
}

pub fn mount(
    cx: &mut App,
    parent: NonZeroIsize,
    (width, height): (i32, i32),
    keyboard: Option<WaylandHost>,
) -> gpui::Result<Windows> {
    let child = |bounds: Bounds<Pixels>| WindowOptions {
        native_child_parent: Some(parent),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        focus: false,
        ..WindowOptions::default()
    };
    let sidebar = cx.open_window_now(
        child(Bounds::new(
            point(px(0.), px(0.)),
            size(px(SIDEBAR_WIDTH as f32), px(height as f32)),
        )),
        |_, cx| {
            cx.new(|_| Chrome {
                toolbar: None,
                pressed: false,
            })
        },
    )?;
    let toolbar = cx.open_window_now(
        child(Bounds::new(
            point(px(SIDEBAR_WIDTH as f32), px(0.)),
            size(
                px((width - SIDEBAR_WIDTH) as f32),
                px(TOOLBAR_HEIGHT as f32),
            ),
        )),
        |_, cx| {
            let editor =
                cx.new(|cx| kr_ui::TextInput::new("probe-text", t!("probe-linux-editor"), cx));
            editor.update(cx, |editor, cx| {
                editor.set_placeholder(t!("probe-linux-editor"), cx)
            });
            cx.new(|_| Chrome {
                toolbar: Some(Toolbar {
                    keyboard: keyboard.map(|host| (host, parent)),
                    editor,
                    menu: None,
                }),
                pressed: false,
            })
        },
    )?;
    Ok(Windows { sidebar, toolbar })
}

pub struct Windows {
    sidebar: WindowHandle<Chrome>,
    toolbar: WindowHandle<Chrome>,
}

impl Windows {
    pub fn close(self, cx: &mut App) {
        drop(self.toolbar.update(cx, |chrome, window, cx| {
            if let Some(menu) = chrome
                .toolbar
                .as_mut()
                .and_then(|toolbar| toolbar.menu.take())
            {
                drop(menu.update(cx, |menu, window, cx| {
                    if let Some(submenu) = menu.submenu.take() {
                        drop(submenu.update(cx, |_, window, _| window.remove_window()));
                    }
                    window.remove_window();
                }));
            }
            window.remove_window();
        }));
        drop(
            self.sidebar
                .update(cx, |_, window, _| window.remove_window()),
        );
    }

    pub fn resize(&self, (width, height): (i32, i32), cx: &mut App) -> gpui::Result<()> {
        self.sidebar.update(cx, |_, window, _| {
            window.set_native_child_bounds(Bounds::new(
                point(px(0.), px(0.)),
                size(px(SIDEBAR_WIDTH as f32), px(height as f32)),
            ))
        })??;
        self.toolbar.update(cx, |_, window, _| {
            window.set_native_child_bounds(Bounds::new(
                point(px(SIDEBAR_WIDTH as f32), px(0.)),
                size(
                    px((width - SIDEBAR_WIDTH) as f32),
                    px(TOOLBAR_HEIGHT as f32),
                ),
            ))
        })??;
        Ok(())
    }
}
