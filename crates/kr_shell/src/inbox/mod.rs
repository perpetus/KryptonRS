//! Unread mail beside a hovered mail tab.
//!
//! The panel takes pointer input but never keyboard focus, so the page keeps
//! it. It opens after a short rest on the tab and closes once the pointer has
//! left both the tab and the panel. [`Store`] owns the open request; closing it
//! there closes the panel and drops the mail.

mod card_place;
mod view;

use std::{cell::Cell, num::NonZeroU32, rc::Rc, time::Duration};

use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Bounds, Context, Entity, Subscription, Task,
    WeakEntity, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions,
    point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, size,
};
use kr_core::{
    core::{
        geometry::{Point, Rect},
        ids::TabId,
    },
    layout::inbox_panel::{InboxPanelRequest, InboxPanelSide, place_inbox_panel},
    model::{layout::TabLayout, menu::MenuKind, tabs::TabFlag},
};
use kr_ui::{ActiveTheme as _, tokens::inbox::INBOX_PANEL};

use crate::chrome::hidden_popups;
use crate::{Browser, DirtySignal, ShellHost, ShellSession};

use self::view::{InboxView, PanelFrame};

/// The request on screen and the tab it hangs from.
#[derive(Clone, Copy)]
struct OpenPanel {
    request: NonZeroU32,
    tab: TabId,
    anchor: Rect,
    /// Selecting a tab closes the panel.
    active: Option<TabId>,
}

/// Follows the pointer over mail tabs and owns the retained popup window.
pub(crate) struct InboxHost {
    session: WeakEntity<ShellSession>,
    browser: Rc<dyn Browser>,
    host: Rc<dyn ShellHost>,
    popup: Option<WindowHandle<InboxView>>,
    visible: bool,
    opening: bool,
    hovered: Option<(TabId, Rect)>,
    open: Option<OpenPanel>,
    panel_hovered: bool,
    menu_open: bool,
    /// The card on screen, in frame-client DIPs.
    card: Rc<Cell<Rect>>,
    show_task: Option<Task<()>>,
    hide_task: Option<Task<()>>,
    allow_close: Rc<Cell<bool>>,
    _subscriptions: [Subscription; 2],
}

impl InboxHost {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        browser: Rc<dyn Browser>,
        host: Rc<dyn ShellHost>,
        signal: &Entity<DirtySignal>,
        menu_signal: &Entity<DirtySignal>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = [
            cx.observe(signal, |this, _, cx| this.sync(cx)),
            cx.observe(menu_signal, |this, _, cx| this.sync(cx)),
        ];
        Self {
            session,
            browser,
            host,
            popup: None,
            visible: false,
            opening: false,
            hovered: None,
            open: None,
            panel_hovered: false,
            menu_open: false,
            card: Rc::default(),
            show_task: None,
            hide_task: None,
            allow_close: Rc::default(),
            _subscriptions: subscriptions,
        }
    }

    /// The pointer entered a mail tab at `anchor`, in frame-client DIPs.
    pub(crate) fn enter_tab(&mut self, tab: TabId, anchor: Rect, cx: &mut Context<Self>) {
        self.hovered = Some((tab, anchor));
        self.show_task = None;
        self.hide_task = None;
        match &mut self.open {
            Some(open) if open.tab == tab => open.anchor = anchor,
            Some(_) => self.show(tab, anchor, cx),
            None => {
                self.show_task = Some(Self::after(INBOX_PANEL.show_delay, cx, move |this, cx| {
                    if let Some((hovered, anchor)) = this.hovered.filter(|(id, _)| *id == tab) {
                        this.show(hovered, anchor, cx);
                    }
                }));
            }
        }
    }

    /// The pointer left `tab`, or went to a tab without an inbox.
    pub(crate) fn leave_tab(&mut self, tab: Option<TabId>, cx: &Context<Self>) {
        if tab.is_some() && self.hovered.map(|(id, _)| id) != tab {
            return;
        }
        self.hovered = None;
        self.show_task = None;
        self.schedule_hide(cx);
    }

    fn hover_panel(&mut self, hovered: bool, cx: &Context<Self>) {
        self.panel_hovered = hovered;
        if hovered {
            self.hide_task = None;
        } else {
            self.schedule_hide(cx);
        }
    }

    pub(crate) const fn has_pointer_target(&self) -> bool {
        self.hovered.is_some() || self.open.is_some()
    }

    /// Catches exits the elements missed, such as a move straight onto the page.
    pub(crate) fn refresh_pointer(&mut self, at: Point, cx: &Context<Self>) {
        if let Some((tab, _)) = self.hovered.filter(|(_, anchor)| !anchor.contains(at)) {
            self.leave_tab(Some(tab), cx);
        }
        if self.panel_hovered && !self.card.get().contains(at) {
            self.hover_panel(false, cx);
        }
    }

    /// Closes the panel. A resting pointer opens it again only after leaving.
    pub(crate) fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.show_task = None;
        self.hide_task = None;
        self.panel_hovered = false;
        self.menu_open = false;
        let open = self.open.take();
        self.hide_popup(cx);
        if let Some(open) = open {
            self.finish(open.request, cx);
        }
    }

    pub(crate) fn destroy(&mut self, cx: &mut App) {
        self.show_task = None;
        self.hide_task = None;
        self.open = None;
        self.visible = false;
        self.allow_close.set(true);
        if let Some(popup) = self.popup.take() {
            drop(popup.update(cx, |view, window, cx| {
                view.prepare_hidden(cx);
                window.hide_anchored_popup();
                window.remove_window();
            }));
        }
    }

    fn after(
        delay: Duration,
        cx: &Context<Self>,
        run: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) -> Task<()> {
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            cx.background_executor().timer(delay).await;
            drop(this.update(cx, run));
        })
    }

    fn schedule_hide(&mut self, cx: &Context<Self>) {
        if self.open.is_none() {
            return;
        }
        self.hide_task = Some(Self::after(INBOX_PANEL.hide_delay, cx, |this, cx| {
            let on_tab = this
                .open
                .zip(this.hovered)
                .is_some_and(|(open, (tab, _))| open.tab == tab);
            if !on_tab && !this.panel_hovered && !this.menu_open {
                this.dismiss(cx);
            }
        }));
    }

    fn show(&mut self, tab: TabId, anchor: Rect, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        if !session.read(cx).shows_inbox(tab) || session.read(cx).has_owning_transient_surface() {
            return;
        }
        let previous = self.open.take();
        self.panel_hovered = false;
        let request = session.update(cx, |session, cx| session.begin_inbox(tab, cx));
        self.open = Some(OpenPanel {
            request,
            tab,
            anchor,
            active: session.read(cx).store().tabs().active(),
        });
        let browser = Rc::clone(&self.browser);
        cx.defer(move |cx| {
            if let Some(previous) = previous {
                browser.cancel_inbox_preview(previous.request, cx);
            }
            browser.request_inbox_preview(request, tab, cx);
        });
        self.sync(cx);
    }

    fn finish(&self, request: NonZeroU32, cx: &mut Context<Self>) {
        let browser = Rc::clone(&self.browser);
        let session = self.session.clone();
        cx.defer(move |cx| {
            browser.cancel_inbox_preview(request, cx);
            drop(session.update(cx, |session, cx| session.end_inbox(request, cx)));
        });
    }

    fn hide_popup(&mut self, cx: &mut App) {
        if !std::mem::take(&mut self.visible) {
            return;
        }
        let Some(popup) = self.popup else {
            return;
        };
        let presented = self
            .session
            .upgrade()
            .is_some_and(|session| session.read(cx).presented());
        let hidden = popup.update(cx, |view, window, cx| {
            hidden_popups::hide(window, cx);
            if presented {
                view.play_exit(window, cx);
            }
            view.prepare_hidden(cx);
        });
        if hidden.is_err() {
            self.popup = None;
        }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.open else {
            return;
        };
        let Some(session) = self.session.upgrade() else {
            self.destroy(cx);
            return;
        };
        let guard = session.read(cx);
        let store = guard.store();
        let menu_open = store
            .menu()
            .is_some_and(|menu| menu.request.kind == MenuKind::Inbox);
        let live = guard.shows_inbox(open.tab)
            && store.tabs().active() == open.active
            && store
                .inbox()
                .open()
                .is_some_and(|inbox| inbox.request == open.request)
            && (menu_open || !guard.has_owning_transient_surface());
        let frame = Self::frame(guard, open, cx).filter(|_| live);
        let Some(frame) = frame else {
            self.dismiss(cx);
            return;
        };
        if std::mem::replace(&mut self.menu_open, menu_open) && !menu_open {
            self.schedule_hide(cx);
        }
        let weak = cx.weak_entity();
        self.host.with_popup_anchor(
            Box::new(move |parent, cx| {
                drop(weak.update(cx, |this, cx| {
                    if this.open.is_some_and(|now| now.request == open.request) {
                        this.present(parent, frame, cx);
                    }
                }));
            }),
            cx,
        );
    }

    /// The panel's place, or `None` while its tab is off screen.
    fn frame(session: &ShellSession, open: OpenPanel, cx: &App) -> Option<PanelFrame> {
        let store = session.store();
        let layout = session.layout();
        let vertical = layout.tabs == TabLayout::Vertical;
        let (strip, shown) = if vertical {
            (layout.sidebar, layout.sidebar_visible)
        } else {
            (layout.tab_strip, layout.tab_strip_visible)
        };
        let anchor = open.anchor;
        let on_screen = shown
            && !anchor.is_empty()
            && anchor.right() > strip.x
            && anchor.x < strip.right()
            && anchor.bottom() > strip.y
            && anchor.y < strip.bottom();
        if !on_screen {
            return None;
        }
        let essential = store
            .tabs()
            .find(open.tab)
            .is_some_and(|tab| tab.flags.has(TabFlag::Favorite));
        let window = session.window_state();
        let placement = place_inbox_panel(
            window.client,
            &InboxPanelRequest {
                anchor,
                side: match (vertical, essential) {
                    (true, false) => InboxPanelSide::Beside,
                    (true, true) => InboxPanelSide::Corner,
                    (false, _) => InboxPanelSide::Below,
                },
                leftwards: if vertical {
                    layout.sidebar_on_right
                } else {
                    store.window().right_to_left
                },
                width: INBOX_PANEL.width.into(),
                max_height: f32::from(INBOX_PANEL.list_max_height)
                    + 2.0 * f32::from(cx.theme().sizes.menu.border_width),
                gap: INBOX_PANEL.row_offset.into(),
            },
        );
        (!placement.bounds.is_empty())
            .then(|| PanelFrame::new(placement, anchor, window.scale_factor, cx))
    }

    fn present(&mut self, parent: AnyWindowHandle, frame: PanelFrame, cx: &mut Context<Self>) {
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let origin = self
            .host
            .popup_parent_origin(parent, cx)
            .unwrap_or_else(|| {
                let guard = session.read(cx);
                guard.parent_offset_in_frame(
                    parent.window_id(),
                    &guard.layout(),
                    guard.window_state().client,
                )
            });
        let bounds = frame.window_bounds();
        let window_size = size(px(bounds.width), px(bounds.height));
        let placement = PopupOptions {
            parent,
            anchor_rect: Bounds::new(
                point(px(bounds.x - origin.0), px(bounds.y - origin.1)),
                window_size,
            ),
            anchor: PopupAnchor::TopLeft,
            gravity: PopupGravity::BottomRight,
            constraint_adjustment: PopupConstraintAdjustment::empty(),
            offset: point(px(0.0), px(0.0)),
            grab: false,
        };
        if let Some(popup) = self.popup {
            let entering = !self.visible;
            let shown = popup.update(cx, |view, window, cx| {
                view.sync(frame, cx);
                if entering {
                    view.prepare_shown(window, cx);
                }
                hidden_popups::show(window, &placement, window_size, false, cx);
            });
            if shown.is_ok() {
                self.visible = true;
                return;
            }
            self.popup = None;
            self.visible = false;
        }
        if std::mem::replace(&mut self.opening, true) {
            return;
        }
        self.create(placement, window_size, frame, cx);
    }

    /// Creates the retained window hidden; [`Self::sync`] then shows it.
    fn create(
        &self,
        placement: PopupOptions,
        window_size: gpui::Size<gpui::Pixels>,
        frame: PanelFrame,
        cx: &mut Context<Self>,
    ) {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.0), px(0.0)),
                window_size,
            ))),
            titlebar: None,
            focus: false,
            show: false,
            kind: WindowKind::AnchoredPopup(placement),
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            // The menu backdrop takes the bottom composition slot.
            topmost_direct_composition: true,
            ..WindowOptions::default()
        };
        let session = self.session.clone();
        let host = Rc::clone(&self.host);
        let panel = cx.weak_entity();
        let card = Rc::clone(&self.card);
        let allow_close = Rc::clone(&self.allow_close);
        let closed = Rc::clone(&self.allow_close);
        let opened = cx.open_window(options, move |window, cx| {
            window.on_window_should_close(cx, move |_, _| allow_close.get());
            cx.new(|cx| InboxView::new(session, host, panel, card, frame, window, cx))
        });
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            let opened = opened.await;
            let kept = this
                .update(cx, |this, cx| {
                    this.opening = false;
                    match &opened {
                        Ok(popup) if !closed.get() => {
                            this.popup = Some(*popup);
                            this.sync(cx);
                            true
                        }
                        Ok(_) => false,
                        Err(error) => {
                            log::warn!("inbox: failed to open the panel: {error:#}");
                            this.dismiss(cx);
                            true
                        }
                    }
                })
                .unwrap_or(false);
            if !kept && let Ok(popup) = opened {
                closed.set(true);
                drop(popup.update(cx, |_, window, _| window.remove_window()));
            }
        })
        .detach();
    }
}
