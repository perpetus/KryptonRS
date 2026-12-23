//! Task Manager and Site Permissions top-level tool windows
//! (`browser_tools_window.cpp:1-683`).
//!
//! Each window is created lazily on first open, kept hidden instead of
//! destroyed on close, and notifies [`ShellHost::tool_window_visibility_changed`]
//! so `kr_embed` attaches the shared `tool_window.rs` Win32 owner, DWM
//! titlebar theme, min-size subclass, and hover-refresh-on-hide hook.

pub(crate) mod icons;
mod permissions_view;
mod tasks_view;

use std::{cell::Cell, rc::Rc};

use gpui::{
    App, AppContext as _, AsyncApp, Bounds, Context, Entity, Subscription, TitlebarOptions,
    WeakEntity, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions,
    point, size,
};
use kr_ui::tokens::settings::BROWSER_TOOLS;

use crate::{Browser, DirtySignal, ShellHost, ShellSession, ToolWindowKind};

use self::{permissions_view::SitePermissionsView, tasks_view::TaskManagerView};

/// Coordinates lazy creation, visibility, theme refresh, and hide/close for
/// the Task Manager and Site Permissions top-level tool windows.
pub(crate) struct BrowserToolsHost {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    host: Rc<dyn ShellHost>,
    tasks_window: Option<WindowHandle<TaskManagerView>>,
    tasks_visible: bool,
    tasks_serial: u32,
    permissions_window: Option<WindowHandle<SitePermissionsView>>,
    permissions_visible: bool,
    permissions_serial: u32,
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
            tasks_visible: false,
            tasks_serial: 0,
            permissions_window: None,
            permissions_visible: false,
            permissions_serial: 0,
            allow_close: Rc::new(Cell::new(false)),
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn destroy(&mut self, cx: &mut App) {
        self.allow_close.set(true);
        self.tasks_visible = false;
        self.permissions_visible = false;
        if let Some(window) = self.tasks_window.take() {
            drop(window.update(cx, |_, window, _| window.remove_window()));
        }
        if let Some(window) = self.permissions_window.take() {
            drop(window.update(cx, |_, window, _| window.remove_window()));
        }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            self.destroy(cx);
            return;
        };
        let (tasks_open, tasks_serial, perms_open, perms_serial, perms_origin) = {
            let guard = session_entity.read(cx);
            let store = guard.store();
            (
                store.tasks().open,
                store.tasks().serial,
                store.permissions().open,
                store.permissions().serial,
                store.permissions().origin.clone(),
            )
        };

        self.sync_tasks(tasks_open, tasks_serial, cx);
        self.sync_permissions(perms_open, perms_serial, perms_origin, cx);
    }

    fn sync_tasks(&mut self, open: bool, serial: u32, cx: &mut Context<Self>) {
        if !open {
            if self.tasks_visible {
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
                    }
                }
            }
            return;
        }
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

        let title = kr_i18n::t!("browser-tools-task-manager");
        let options = tool_window_options(title);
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
                drop(weak_self.update(cx, |this, _| {
                    this.tasks_window = Some(window);
                    this.tasks_visible = true;
                    this.tasks_serial = serial;
                }));
            }
            Err(error) => {
                log::warn!("browser_tools: failed to open Task Manager: {error:#}");
            }
        })
        .detach();
    }

    fn sync_permissions(
        &mut self,
        open: bool,
        serial: u32,
        _origin: String,
        cx: &mut Context<Self>,
    ) {
        if !open {
            if self.permissions_visible {
                self.permissions_visible = false;
                if let Some(window) = self.permissions_window {
                    let host = Rc::clone(&self.host);
                    let updated = window.update(cx, |_, window, cx| {
                        SitePermissionsView::prepare_hidden(cx);
                        host.tool_window_visibility_changed(
                            ToolWindowKind::SitePermissions,
                            window,
                            false,
                        );
                    });
                    if updated.is_err() {
                        self.permissions_window = None;
                    }
                }
            }
            return;
        }
        if let Some(window) = self.permissions_window {
            let activate = !self.permissions_visible || self.permissions_serial != serial;
            self.permissions_serial = serial;
            self.permissions_visible = true;
            let host = Rc::clone(&self.host);
            let updated = window.update(cx, |view, window, cx| {
                view.sync_from_session(cx);
                if activate {
                    host.tool_window_visibility_changed(
                        ToolWindowKind::SitePermissions,
                        window,
                        true,
                    );
                    window.activate_window();
                }
            });
            if updated.is_ok() {
                return;
            }
            self.permissions_window = None;
            self.permissions_visible = false;
        }

        let title = kr_i18n::t!("browser-tools-site-permissions");
        let options = tool_window_options(title);
        let session_clone = self.session.clone();
        let browser = Rc::clone(&self.browser);
        let host = Rc::clone(&self.host);
        let allow_close = Rc::clone(&self.allow_close);
        let open_task = cx.open_window(options, move |window, cx| {
            if let Some(session) = session_clone.upgrade() {
                window.set_context_entity(session.entity_id(), cx);
            }
            let view = cx.new(|cx| {
                SitePermissionsView::new(session_clone, browser, allow_close, window, cx)
            });
            host.configure_tool_window(
                ToolWindowKind::SitePermissions,
                window,
                f32::from(BROWSER_TOOLS.width),
                f32::from(BROWSER_TOOLS.height),
                f32::from(BROWSER_TOOLS.minimum_width),
                f32::from(BROWSER_TOOLS.minimum_height),
            );
            host.tool_window_visibility_changed(ToolWindowKind::SitePermissions, window, true);
            view
        });
        let weak_self = cx.weak_entity();
        cx.spawn(async move |_, cx: &mut AsyncApp| match open_task.await {
            Ok(window) => {
                drop(weak_self.update(cx, |this, _| {
                    this.permissions_window = Some(window);
                    this.permissions_visible = true;
                    this.permissions_serial = serial;
                }));
            }
            Err(error) => {
                log::warn!("browser_tools: failed to open Site Permissions: {error:#}");
            }
        })
        .detach();
    }
}

fn tool_window_options(title: gpui::SharedString) -> WindowOptions {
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
        kind: WindowKind::Normal,
        is_movable: true,
        is_resizable: true,
        is_minimizable: true,
        window_background: WindowBackgroundAppearance::Opaque,
        ..WindowOptions::default()
    }
}
