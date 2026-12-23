//! Transient inline browser notification toast (`shell_view.cpp:1135-1206`).
//!
//! Renders a lazy, passive (`grab: false`, click-through) anchored popup at the
//! top corner opposite the sidebar using [`NOTIFICATION`] tokens, fades it in,
//! and auto-hides it after `duration_ms` with a serial guard so newer toasts
//! cancel earlier timers.

mod view;

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Context, Entity, Subscription, Task,
    WeakEntity, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions,
    point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, size,
};
use kr_core::{
    core::geometry::Rect,
    layout::popup_layout::{PopupExtent, place_notification},
};
use kr_ui::ActiveTheme as _;
use kr_ui::tokens::chrome::NOTIFICATION;

use crate::chrome::hidden_popups;
use crate::{DirtySignal, ShellHost, ShellSession};

use self::view::NotificationView;

struct PageLink {
    title: std::sync::Arc<str>,
    url: String,
}

type ShareAction = Rc<dyn Fn(&mut App)>;

struct Toast {
    text: String,
    page_link: Option<PageLink>,
    copied: bool,
}

/// Coordinates lazy creation, placement, fade-in, and timed auto-hide for the
/// transient notification toast of one [`ShellSession`].
pub(crate) struct NotificationHost {
    session: WeakEntity<ShellSession>,
    host: Rc<dyn ShellHost>,
    popup: Option<WindowHandle<NotificationView>>,
    visible: bool,
    active_serial: u64,
    hide_task: Option<Task<()>>,
    allow_close: Rc<Cell<bool>>,
    _subscriptions: Vec<Subscription>,
}

impl NotificationHost {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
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
            host,
            popup: None,
            visible: false,
            active_serial: 0,
            hide_task: None,
            allow_close: Rc::new(Cell::new(false)),
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn hide(&mut self, cx: &mut App) {
        self.hide_task = None;
        let Some(popup) = self.popup else {
            self.visible = false;
            return;
        };
        if !self.visible {
            return;
        }
        self.visible = false;
        let direction = self.session.upgrade().and_then(|session| {
            let session = session.read(cx);
            session
                .presented()
                .then_some(session.store().window().right_to_left)
        });
        let updated = popup.update(cx, |view, window, cx| {
            view.stop_animation(cx);
            hidden_popups::hide(window, cx);
            if let Some(rtl) = direction {
                crate::chrome::anchored_exit::play(
                    window,
                    Bounds::new(point(px(0.0), px(0.0)), window.viewport_size()),
                    rtl,
                    kr_core::model::appearance::MenuMaterialKind::Solid,
                    None,
                    cx,
                );
            }
        });
        if updated.is_err() {
            self.popup = None;
        }
    }

    pub(crate) fn destroy(&mut self, cx: &mut App) {
        self.hide_task = None;
        self.visible = false;
        let Some(popup) = self.popup.take() else {
            return;
        };
        self.allow_close.set(true);
        drop(popup.update(cx, |view, window, cx| {
            view.stop_animation(cx);
            window.hide_anchored_popup();
            window.remove_window();
        }));
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let Some(session_entity) = self.session.upgrade() else {
            self.destroy(cx);
            return;
        };
        let (presented, notification, client, sidebar_on_right) = {
            let guard = session_entity.read(cx);
            (
                guard.presented(),
                guard.notification().map(|(serial, text)| {
                    let tabs = guard.store().tabs();
                    // The v2 callback has only its localized message.
                    let copied = text == kr_i18n::t!("notification-copy-confirmation").as_ref();
                    let page_link = copied
                        .then(|| {
                            let tab = tabs.active().and_then(|id| tabs.find(id))?;
                            if !kr_core::model::url_drop::is_dropped_web_url(&tab.url)
                                || !self.host.can_share_page()
                            {
                                return None;
                            }
                            Some(PageLink {
                                title: tab.title.clone(),
                                url: tab.url.clone(),
                            })
                        })
                        .flatten();
                    (
                        serial,
                        Toast {
                            text: text.to_owned(),
                            page_link,
                            copied,
                        },
                    )
                }),
                guard.window_state().client,
                guard.layout().sidebar_on_right,
            )
        };
        let Some((serial, toast)) = notification.filter(|_| presented && !client.is_empty()) else {
            self.hide(cx);
            return;
        };
        if serial == self.active_serial && self.visible {
            return;
        }
        self.active_serial = serial;

        let weak_host = cx.weak_entity();
        self.host.with_popup_anchor(
            Box::new(move |parent, cx| {
                drop(weak_host.update(cx, |this, cx| {
                    this.show_for_parent(parent, serial, toast, client, sidebar_on_right, cx);
                }));
            }),
            cx,
        );
    }

    fn show_for_parent(
        &mut self,
        parent: AnyWindowHandle,
        serial: u64,
        toast: Toast,
        client: Rect,
        sidebar_on_right: bool,
        cx: &mut Context<Self>,
    ) {
        if self.active_serial != serial {
            return;
        }
        let Some(session_entity) = self.session.upgrade() else {
            return;
        };
        let (presented, parent_offset, gradient) = {
            let guard = session_entity.read(cx);
            if !guard.presented() {
                return;
            }
            let offset = guard.parent_offset_in_frame(parent.window_id(), &guard.layout(), client);
            (true, offset, guard.active_gradient(cx))
        };
        if !presented {
            return;
        }

        let width_limit = (client.width - 2.0 * f32::from(NOTIFICATION.margin)).max(0.0);
        let interactive = toast.page_link.is_some();
        let action_width = if interactive {
            f32::from(NOTIFICATION.share_width)
        } else {
            0.0
        };
        let icon_width = if toast.copied {
            f32::from(cx.theme().spacing.icon_size + NOTIFICATION.label_margin)
        } else {
            0.0
        };
        let extras = action_width + icon_width;
        let estimated_width =
            measure_toast_width(&toast.text, (width_limit - extras).max(0.0)) + extras;
        let desired = PopupExtent {
            width: estimated_width,
            height: f32::from(NOTIFICATION.height),
        };
        let frame = place_notification(client, desired, sidebar_on_right);
        if frame.is_empty() {
            return;
        }
        let window_size = size(px(frame.width), px(frame.height));
        let anchor_rect = Bounds::new(
            point(px(frame.x - parent_offset.0), px(frame.y - parent_offset.1)),
            window_size,
        );
        let popup_options = PopupOptions {
            parent,
            anchor_rect,
            anchor: PopupAnchor::TopLeft,
            gravity: PopupGravity::BottomRight,
            constraint_adjustment: PopupConstraintAdjustment::empty(),
            offset: point(px(0.0), px(0.0)),
            grab: false,
        };
        let weak = cx.weak_entity();
        let action: Option<ShareAction> = toast.page_link.map(|page| {
            let run: ShareAction = Rc::new(move |cx| {
                drop(weak.update(cx, |this, cx| {
                    if this.active_serial == serial && this.visible {
                        let host = Rc::clone(&this.host);
                        this.hide(cx);
                        let title = page.title.clone();
                        let url = page.url.clone();
                        cx.defer(move |_| host.share_page(&url, &title));
                    }
                }));
            });
            run
        });

        if let Some(popup) = self.popup {
            let host = Rc::clone(&self.host);
            let shown = popup.update(cx, |view, window, cx| {
                host.configure_notification_popup(window, interactive);
                view.set_content(
                    toast.text.clone(),
                    gradient,
                    action.clone(),
                    toast.copied,
                    cx,
                );
                hidden_popups::show(window, &popup_options, window_size, false, cx);
            });
            if shown.is_ok() {
                self.visible = true;
                self.schedule_hide(serial, cx);
                return;
            }
            self.popup = None;
            self.visible = false;
        }

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.0), px(0.0)),
                window_size,
            ))),
            titlebar: None,
            focus: false,
            show: true,
            kind: WindowKind::AnchoredPopup(popup_options),
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..WindowOptions::default()
        };
        let host = Rc::clone(&self.host);
        let allow_close = Rc::clone(&self.allow_close);
        let opened = cx.open_window(options, move |window, cx| {
            host.configure_notification_popup(window, interactive);
            cx.new(|cx| {
                NotificationView::new(
                    toast.text,
                    gradient,
                    action,
                    toast.copied,
                    allow_close,
                    window,
                    cx,
                )
            })
        });
        let weak_self = cx.weak_entity();
        cx.spawn(async move |_, cx: &mut AsyncApp| match opened.await {
            Ok(window) => {
                drop(weak_self.update(cx, |this, cx| {
                    this.popup = Some(window);
                    this.visible = true;
                    if this.active_serial == serial {
                        this.schedule_hide(serial, cx);
                    }
                }));
            }
            Err(error) => {
                log::warn!("notification: failed to open toast window: {error:#}");
            }
        })
        .detach();
    }

    fn schedule_hide(&mut self, serial: u64, cx: &Context<Self>) {
        let duration = Duration::from_millis(
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "notification duration token is a positive millisecond count"
            )]
            {
                NOTIFICATION.duration_ms.max(0.0).round() as u64
            },
        );
        let weak = cx.weak_entity();
        self.hide_task = Some(cx.spawn(async move |_, cx: &mut AsyncApp| {
            cx.background_executor().timer(duration).await;
            drop(weak.update(cx, |this, cx| {
                if this.active_serial == serial {
                    this.hide(cx);
                }
            }));
        }));
    }
}

/// Conservative DIP width estimate matching `Notification`'s padding and font size
/// before layout runs. Exact wrapping stays inside the viewport clamp.
fn measure_toast_width(text: &str, width_limit: f32) -> f32 {
    if width_limit <= 0.0 {
        return 0.0;
    }
    let horizontal_pad =
        2.0 * (f32::from(NOTIFICATION.padding) + f32::from(NOTIFICATION.label_margin));
    let approx_char_w = f32::from(NOTIFICATION.font_size) * 0.56;
    let estimated = text.chars().count() as f32 * approx_char_w + horizontal_pad + 8.0;
    estimated.clamp(f32::from(NOTIFICATION.height).min(width_limit), width_limit)
}
