//! Task Manager top-level tool window (`browser_tools_window.cpp:1-683`).
//!
//! The window is created lazily on first open, kept hidden instead of
//! destroyed on close, and notifies [`ShellHost::tool_window_visibility_changed`]
//! so `kr_embed` attaches the shared `tool_window.rs` Win32 owner, DWM
//! titlebar theme, min-size subclass, and hover-refresh-on-hide hook.

pub(crate) mod icons;
mod tasks_view;

use std::{cell::Cell, num::NonZeroIsize, rc::Rc};

use gpui::{
    App, AppContext as _, AsyncApp, Bounds, Context, Entity, Subscription, Task, TitlebarOptions,
    WeakEntity, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions,
    point, size,
};
use kr_ui::tokens::settings::BROWSER_TOOLS;

use crate::{
    Browser, DirtySignal, ShellHost, ShellSession, ToolWindowKind,
    chrome::{hidden_tools, window_frame},
};

use self::tasks_view::TaskManagerView;

/// Coordinates lazy creation, visibility, theme refresh, and hide/close for
/// the Task Manager window.
pub(crate) struct BrowserToolsHost {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    host: Rc<dyn ShellHost>,
    tasks_window: Option<WindowHandle<TaskManagerView>>,
    /// An open is under way. Tasks arrive one by one meanwhile, and each
    /// arrival syncs again, so without this each would open another window.
    tasks_opening: bool,
    tasks_visible: bool,
    tasks_serial: u32,
    /// Closes the window if it stays hidden.
    tasks_idle: Option<Task<()>>,
    allow_close: Rc<Cell<bool>>,
    _subscriptions: Vec<Subscription>,
}

impl BrowserToolsHost {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        host: Rc<dyn ShellHost>,
        signal: &Entity<DirtySignal>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut subscriptions = Vec::with_capacity(1);
        subscriptions.push(cx.observe(signal, |this, _, cx| {
            this.sync(cx);
        }));
        Self {
            session,
            browser,
            host,
            tasks_window: None,
            tasks_opening: false,
            tasks_visible: false,
            tasks_serial: 0,
            tasks_idle: None,
            allow_close: Rc::new(Cell::new(false)),
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn destroy(&mut self, cx: &mut App) {
        self.allow_close.set(true);
        self.close(cx);
    }

    /// Keeps a hidden window for a while, then lets its memory go.
    fn close_when_idle(&mut self, cx: &Context<Self>) {
        self.tasks_idle = Some(hidden_tools::close_later(cx, |this, cx| {
            if let Some(idle) = this.tasks_idle.take() {
                // This is that task, which ends here by itself.
                idle.detach();
            }
            if !this.tasks_visible {
                this.close(cx);
            }
        }));
    }

    fn close(&mut self, cx: &mut App) {
        self.tasks_visible = false;
        self.tasks_idle = None;
        if let Some(window) = self.tasks_window.take() {
            self.host.tool_window_closing(ToolWindowKind::TaskManager);
            drop(window.update(cx, |_, window, _| window.remove_window()));
        }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            self.destroy(cx);
            return;
        };
        let (open, serial) = {
            let tasks = session_entity.read(cx).store().tasks();
            (tasks.open, tasks.serial)
        };
        self.sync_tasks(open, serial, cx);
    }

    fn sync_tasks(&mut self, open: bool, serial: u32, cx: &mut Context<Self>) {
        if !open {
            if !self.host.hides_tool_windows() {
                self.close(cx);
            } else if self.tasks_visible {
                self.tasks_visible = false;
                if let Some(window) = self.tasks_window {
                    let host = Rc::clone(&self.host);
                    let updated = window.update(cx, |_, window, cx| {
                        TaskManagerView::prepare_hidden(cx);
                        host.tool_window_visibility_changed(
                            ToolWindowKind::TaskManager,
                            window,
                            false,
                        );
                    });
                    if updated.is_err() {
                        self.tasks_window = None;
                    } else {
                        self.close_when_idle(cx);
                    }
                }
            }
            return;
        }
        self.tasks_idle = None;
        if let Some(window) = self.tasks_window {
            let activate = !self.tasks_visible || self.tasks_serial != serial;
            self.tasks_serial = serial;
            self.tasks_visible = true;
            let host = Rc::clone(&self.host);
            let updated = window.update(cx, |view, window, cx| {
                view.sync_from_session(cx);
                if activate {
                    host.tool_window_visibility_changed(ToolWindowKind::TaskManager, window, true);
                    window.activate_window();
                }
            });
            if updated.is_ok() {
                return;
            }
            self.tasks_window = None;
            self.tasks_visible = false;
        }

        if self.tasks_opening {
            return;
        }
        self.tasks_opening = true;
        let title = kr_i18n::t!("browser-tools-task-manager");
        let options = tool_window_options(title, self.host.tool_window_parent());
        let session_clone = self.session.clone();
        let browser = Rc::clone(&self.browser);
        let host = Rc::clone(&self.host);
        let allow_close = Rc::clone(&self.allow_close);
        let open_task = cx.open_window(options, move |window, cx| {
            if let Some(session) = session_clone.upgrade() {
                window.set_context_entity(session.entity_id(), cx);
            }
            let view =
                cx.new(|cx| TaskManagerView::new(session_clone, browser, allow_close, window, cx));
            host.configure_tool_window(
                ToolWindowKind::TaskManager,
                window,
                f32::from(BROWSER_TOOLS.width),
                f32::from(BROWSER_TOOLS.height),
                f32::from(BROWSER_TOOLS.minimum_width),
                f32::from(BROWSER_TOOLS.minimum_height),
            );
            host.tool_window_visibility_changed(ToolWindowKind::TaskManager, window, true);
            view
        });
        let weak_self = cx.weak_entity();
        cx.spawn(async move |_, cx: &mut AsyncApp| match open_task.await {
            Ok(window) => {
                drop(weak_self.update(cx, |this, cx| {
                    this.tasks_opening = false;
                    this.tasks_window = Some(window);
                    this.tasks_visible = true;
                    this.tasks_serial = serial;
                    // Catches up with tasks, or a close, that arrived meanwhile.
                    this.sync(cx);
                }));
            }
            Err(error) => {
                log::warn!("browser_tools: failed to open Task Manager: {error:#}");
                drop(weak_self.update(cx, |this, _| this.tasks_opening = false));
            }
        })
        .detach();
    }
}

fn tool_window_options(title: gpui::SharedString, parent: Option<NonZeroIsize>) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(gpui::px(0.0), gpui::px(0.0)),
            size(BROWSER_TOOLS.width, BROWSER_TOOLS.height),
        ))),
        window_min_size: Some(size(
            BROWSER_TOOLS.minimum_width,
            BROWSER_TOOLS.minimum_height,
        )),
        titlebar: Some(TitlebarOptions {
            title: Some(title),
            appears_transparent: false,
            ..TitlebarOptions::default()
        }),
        focus: true,
        show: true,
        kind: if parent.is_some() {
            WindowKind::Floating
        } else {
            WindowKind::Normal
        },
        native_child_parent: parent,
        is_movable: true,
        is_resizable: true,
        is_minimizable: true,
        window_background: if cfg!(windows) {
            WindowBackgroundAppearance::MicaBackdrop
        } else if cfg!(target_os = "linux") {
            // The frame's shadow and corners need it.
            WindowBackgroundAppearance::Transparent
        } else {
            WindowBackgroundAppearance::Opaque
        },
        window_decorations: window_frame::decorations(),
        ..WindowOptions::default()
    }
}
