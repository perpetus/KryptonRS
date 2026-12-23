//! Retained selection, arrangement and first-use surfaces for browser-owned pages.
mod prompt;
mod split;

use std::rc::Rc;

use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, AvailableSpace, Bounds, Context, Entity,
    Pixels, Styled as _, Subscription, WeakEntity, Window, WindowBackgroundAppearance,
    WindowBounds, WindowHandle, WindowKind, WindowOptions, point,
    popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions},
    px, size,
};
use kr_core::{
    core::geometry::Rect,
    layout::popup_layout::{PopupExtent, place_anchored_popup, popup_viewport},
    model::multi_page::glance::GlanceIdentity,
    presentation::multi_page::{glance_prompt_measure_bounds, place_glance_prompt},
    state::multi_page_state::SplitChooserMode,
};
use kr_ui::tokens::tabs::SPLIT_VIEW;

use crate::chrome::hidden_popups;
use crate::{DirtySignal, ShellHost, ShellSession, host::FlyoutLightDismiss};

use self::{prompt::Prompt, split::Split};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Card {
    Dialog(u64),
    Options(u64),
    Prompt(GlanceIdentity),
}

impl Card {
    const fn grabs(self) -> bool {
        matches!(self, Self::Dialog(_) | Self::Options(_))
    }

    const fn is_dialog(self) -> bool {
        matches!(self, Self::Dialog(_))
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Placement {
    card: Card,
    client: Rect,
    frame: Rect,
    anchor: Rect,
}

fn placement(session: &ShellSession, for_prompt: bool) -> Option<Placement> {
    let client = session.window_state().client;
    if !session.presented() || client.is_empty() {
        return None;
    }
    if for_prompt {
        let glance = session.glance_prompt()?;
        let frame = glance_prompt_measure_bounds(client, glance.prompt_bounds)?;
        return Some(Placement {
            card: Card::Prompt(glance.identity()?),
            client,
            frame,
            anchor: frame,
        });
    }
    let chooser = session.store().multi_page().chooser()?;
    let (card, frame, anchor) = match chooser.mode {
        SplitChooserMode::Selection => (Card::Dialog(chooser.serial), client, client),
        SplitChooserMode::Layout { anchor, .. } => {
            let viewport = popup_viewport(client);
            let frame = Rect {
                width: viewport.width.min(f32::from(SPLIT_VIEW.options_width)),
                height: viewport.height,
                ..anchor
            };
            (Card::Options(chooser.serial), frame, anchor)
        }
    };
    Some(Placement {
        card,
        client,
        frame,
        anchor,
    })
}

#[derive(Default)]
struct Popup {
    window: Option<WindowHandle<PageView>>,
    dialog_window: bool,
    pending: Option<Placement>,
    shown: Option<Placement>,
    serial: u64,
}

impl Popup {
    fn invalidate(&mut self) {
        self.serial = self.serial.wrapping_add(1);
        self.pending = None;
    }
}

pub(crate) struct MultiPageHost {
    session: WeakEntity<ShellSession>,
    host: Rc<dyn ShellHost>,
    split: Popup,
    prompt: Popup,
    _observe: Subscription,
}

impl MultiPageHost {
    pub(crate) fn new(
        session: WeakEntity<ShellSession>,
        host: Rc<dyn ShellHost>,
        signal: &Entity<DirtySignal>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            session,
            host,
            split: Popup::default(),
            prompt: Popup::default(),
            _observe: cx.observe(signal, |this, _, cx| {
                this.sync(false, cx);
                this.sync(true, cx);
            }),
        }
    }

    fn popup(&mut self, prompt: bool) -> &mut Popup {
        if prompt {
            &mut self.prompt
        } else {
            &mut self.split
        }
    }

    fn sync(&mut self, prompt: bool, cx: &mut Context<Self>) {
        let session = self.session.upgrade().map(|s| s.read(cx));
        let next = session.and_then(|s| placement(s, prompt));
        let animate = session.is_some_and(ShellSession::presented);
        let host = Rc::clone(&self.host);
        let popup = self.popup(prompt);
        let Some(next) = next else {
            hide(popup, &*host, animate, cx);
            return;
        };
        if popup.window.is_some() && popup.dialog_window != next.card.is_dialog() {
            hide(popup, &*host, false, cx);
            if let Some(handle) = popup.window.take() {
                remove_later(handle, cx);
            }
        }
        if popup.pending == Some(next) {
            return;
        }
        popup.invalidate();
        popup.pending = Some(next);
        let serial = popup.serial;
        let weak = cx.weak_entity();
        host.with_popup_anchor(
            Box::new(move |parent, cx| {
                drop(weak.update(cx, |this, cx| this.open(prompt, serial, next, parent, cx)));
            }),
            cx,
        );
    }

    fn open(
        &mut self,
        prompt: bool,
        serial: u64,
        next: Placement,
        parent: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        if self.popup(prompt).serial != serial {
            return;
        }
        let Some(session) = self.session.upgrade() else {
            return;
        };
        let state = session.read(cx);
        if placement(state, prompt) != Some(next) {
            return;
        }
        let fallback =
            state.parent_offset_in_frame(parent.window_id(), &state.layout(), next.client);
        let host = Rc::clone(&self.host);
        let origin = host.popup_parent_origin(parent, cx).unwrap_or(fallback);
        let session = self.session.clone();
        let popup = self.popup(prompt);
        if let Some(handle) = popup.window {
            if let Ok(shown) = show(handle, &*host, next, parent, origin, popup.shown, cx) {
                popup.pending = None;
                popup.shown = shown;
                return;
            }
            popup.window = None;
            popup.shown = None;
            remove_later(handle, cx);
        }
        let options = popup_options(parent, next.frame, origin, next.card.grabs());
        let window_options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.0), px(0.0)),
                extent(next.frame),
            ))),
            titlebar: None,
            focus: false,
            show: false,
            kind: WindowKind::AnchoredPopup(options),
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            topmost_direct_composition: true,
            ..WindowOptions::default()
        };
        let weak = cx.weak_entity();
        let view_host = Rc::clone(&host);
        let opened = cx.open_window(window_options, move |window, cx| {
            cx.new(|cx| PageView::new(next.card, session, view_host, window, cx))
        });
        cx.spawn(async move |_, cx: &mut AsyncApp| {
            let result = opened.await;
            cx.update(|cx| {
                let Ok(handle) = result else {
                    if let Err(error) = result {
                        log::warn!("multi-page: unable to open native popup: {error:#}");
                    }
                    drop(weak.update(cx, |this, _| {
                        let popup = this.popup(prompt);
                        if popup.serial == serial {
                            popup.pending = None;
                        }
                    }));
                    return;
                };
                let retained = weak.update(cx, |this, cx| {
                    if !this
                        .session
                        .upgrade()
                        .is_some_and(|s| placement(s.read(cx), prompt) == Some(next))
                    {
                        return false;
                    }
                    let popup = this.popup(prompt);
                    if popup.serial != serial {
                        return false;
                    }
                    popup.pending = None;
                    if let Ok(shown) = show(handle, &*host, next, parent, origin, None, cx) {
                        popup.window = Some(handle);
                        popup.dialog_window = next.card.is_dialog();
                        popup.shown = shown;
                        true
                    } else {
                        false
                    }
                });
                if retained.ok() != Some(true) {
                    remove_later(handle, cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn hide_prompt(&mut self, identity: GlanceIdentity, cx: &mut App) {
        if self
            .prompt
            .shown
            .or(self.prompt.pending)
            .is_some_and(|p| p.card == Card::Prompt(identity))
        {
            hide(&mut self.prompt, &*self.host, false, cx);
        }
    }

    pub(crate) fn focus_prompt(&self, cx: &mut App) -> bool {
        if self.prompt.shown.is_none() {
            return false;
        }
        self.prompt.window.is_some_and(|handle| {
            handle
                .update(cx, |view, window, cx| {
                    let PageView::Prompt(view) = view else {
                        return false;
                    };
                    self.host.focus_glance_prompt(window, cx) && view.focus(window, cx)
                })
                .unwrap_or(false)
        })
    }

    pub(crate) fn destroy(&mut self, cx: &mut App) {
        for popup in [&mut self.prompt, &mut self.split] {
            hide(popup, &*self.host, false, cx);
            if let Some(window) = popup.window.take() {
                remove_later(window, cx);
            }
        }
    }
}

fn hide(popup: &mut Popup, host: &dyn ShellHost, animate: bool, cx: &mut App) {
    popup.invalidate();
    let Some(shown) = popup.shown.take() else {
        return;
    };
    let Some(handle) = popup.window else { return };
    if handle
        .update(cx, |view, window, cx| {
            if !shown.card.grabs() {
                host.glance_prompt_visibility_changed(window, false);
            }
            let retiring = animate && view.retire(window, cx);
            if !retiring {
                hidden_popups::hide(window, cx);
            }
            if shown.card.grabs() {
                host.popup_visibility_changed(window, false);
                host.set_flyout_light_dismiss(window, None);
            }
        })
        .is_err()
    {
        popup.window = None;
        remove_later(handle, cx);
    }
}

fn remove_later(handle: WindowHandle<PageView>, cx: &mut App) {
    cx.defer(move |cx| {
        drop(handle.update(cx, |_, window, _| window.remove_window()));
    });
}

fn show(
    handle: WindowHandle<PageView>,
    host: &dyn ShellHost,
    next: Placement,
    parent: AnyWindowHandle,
    origin: (f32, f32),
    previous: Option<Placement>,
    cx: &mut App,
) -> Result<Option<Placement>, ()> {
    handle
        .update(cx, |view, window, cx| {
            view.sync(next.card, cx);
            let frame = view.frame(next, window, cx);
            let Some(frame) = frame else {
                if !next.card.grabs() {
                    host.glance_prompt_visibility_changed(window, false);
                }
                hidden_popups::hide(window, cx);
                return None;
            };
            let extent = extent(frame);
            let entering = previous.is_none_or(|previous| previous.card != next.card);
            if entering || previous.is_some_and(|previous| previous.frame != frame) {
                let options = popup_options(parent, frame, origin, next.card.grabs());
                if !next.card.grabs() {
                    host.configure_notification_popup(window, true);
                }
                hidden_popups::show(window, &options, extent, entering && next.card.grabs(), cx);
            }
            if next.card.grabs() && entering {
                host.popup_visibility_changed(window, true);
            }
            if let Card::Options(serial) = next.card {
                let session = view.session().clone();
                host.set_flyout_light_dismiss(
                    window,
                    Some(FlyoutLightDismiss {
                        card: Bounds::new(point(px(0.0), px(0.0)), extent),
                        dismiss: Rc::new(move |cx| dismiss(&session, serial, cx)),
                    }),
                );
            } else if !next.card.grabs() && entering {
                host.glance_prompt_visibility_changed(window, true);
            }
            if entering {
                view.enter(window, cx);
            }
            cx.notify();
            Some(Placement { frame, ..next })
        })
        .map_err(|_| ())
}

fn extent(frame: Rect) -> gpui::Size<Pixels> {
    size(px(frame.width.max(1.0)), px(frame.height.max(1.0)))
}

fn popup_options(
    parent: AnyWindowHandle,
    frame: Rect,
    origin: (f32, f32),
    grab: bool,
) -> PopupOptions {
    PopupOptions {
        parent,
        anchor_rect: Bounds::new(
            point(px(frame.x - origin.0), px(frame.y - origin.1)),
            extent(frame),
        ),
        anchor: PopupAnchor::TopLeft,
        gravity: PopupGravity::BottomRight,
        constraint_adjustment: PopupConstraintAdjustment::empty(),
        offset: point(px(0.0), px(0.0)),
        grab,
    }
}

fn dismiss(session: &WeakEntity<ShellSession>, serial: u64, cx: &mut App) {
    drop(session.update(cx, |s, cx| s.dismiss_split_chooser(serial, cx)));
}

enum PageView {
    Dialog(Box<Split>),
    Options(Box<Split>),
    Prompt(Prompt),
}

impl PageView {
    fn new(
        card: Card,
        session: WeakEntity<ShellSession>,
        host: Rc<dyn ShellHost>,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> Self {
        let entity = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            let entity = entity.clone();
            cx.defer(move |cx| {
                if let Some(view) = entity.upgrade() {
                    let view = view.read(cx);
                    if let Some(serial) = view.split().map(Split::serial) {
                        let session = view.session().clone();
                        dismiss(&session, serial, cx);
                    }
                }
            });
            false
        });
        match card {
            Card::Dialog(_) => Self::Dialog(Box::new(Split::new(session, host, true, window, cx))),
            Card::Options(_) => {
                Self::Options(Box::new(Split::new(session, host, false, window, cx)))
            }
            Card::Prompt(identity) => Self::Prompt(Prompt::new(session, identity, cx)),
        }
    }

    const fn split(&self) -> Option<&Split> {
        match self {
            Self::Dialog(view) | Self::Options(view) => Some(view),
            Self::Prompt(_) => None,
        }
    }

    fn session(&self) -> &WeakEntity<ShellSession> {
        match self {
            Self::Dialog(view) | Self::Options(view) => &view.session,
            Self::Prompt(view) => &view.session,
        }
    }

    fn sync(&mut self, card: Card, cx: &App) {
        match self {
            Self::Dialog(view) | Self::Options(view) => view.sync(cx),
            Self::Prompt(view) => {
                if let Card::Prompt(identity) = card {
                    view.identity = identity;
                }
            }
        }
    }

    fn frame(&self, next: Placement, window: &mut Window, cx: &mut App) -> Option<Rect> {
        use gpui::IntoElement as _;
        let frame = next.frame;
        match self {
            Self::Dialog(_) => Some(frame),
            Self::Options(view) => {
                let available = size(
                    AvailableSpace::Definite(px(frame.width)),
                    AvailableSpace::MinContent,
                );
                let measured = view
                    .options(px(frame.height), cx)
                    .into_any_element()
                    .layout_as_root(available, window, cx);
                let desired = PopupExtent {
                    width: frame.width,
                    height: f32::from(measured.height).min(frame.height),
                };
                Some(place_anchored_popup(
                    next.client,
                    next.anchor,
                    desired,
                    false,
                    false,
                ))
            }
            Self::Prompt(view) => {
                let available = size(
                    AvailableSpace::Definite(px(frame.width)),
                    AvailableSpace::MinContent,
                );
                let measured = view
                    .card(None, cx)
                    .w(px(frame.width))
                    .into_any_element()
                    .layout_as_root(available, window, cx);
                place_glance_prompt(frame, f32::from(measured.height))
            }
        }
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self {
            Self::Dialog(view) => view.enter(true, window, cx),
            Self::Options(view) => view.enter(false, window, cx),
            Self::Prompt(_) => {}
        }
    }

    fn retire(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        match self {
            Self::Dialog(view) => view.retire(window, cx),
            Self::Options(_) | Self::Prompt(_) => false,
        }
    }
}

impl gpui::Render for PageView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        use gpui::prelude::*;
        match self {
            Self::Dialog(view) => view.dialog(window, cx).into_any_element(),
            Self::Options(view) => view
                .options(window.viewport_size().height, cx)
                .into_any_element(),
            Self::Prompt(view) => view.card(Some(window), cx).size_full().into_any_element(),
        }
    }
}
