//! Keyboard focus for controls that a pointer press never focuses.
//!
//! The page keeps the keyboard while the pointer works the browser's own
//! controls, so a press must not move focus. Tab, and a request from the host,
//! still reach every control wrapped here.

use gpui::prelude::*;
use gpui::{
    App, Div, ElementId, FocusHandle, Global, IntoElement, Pixels, RenderOnce, Stateful, Window,
    WindowId, px,
};

use crate::{FocusRing, tokens::native_controls::focus};

/// Focus that was asked for by name and the window it last arrived in.
#[derive(Default)]
struct FocusRequests {
    pending: Option<(WindowId, ElementId)>,
    arrived: Option<WindowId>,
}

impl Global for FocusRequests {}

fn window_id(window: &Window) -> WindowId {
    window.window_handle().window_id()
}

/// Gives keyboard focus to the stop whose element id is `control`, as soon as
/// `window` shows it.
pub fn request_focus(control: impl Into<ElementId>, window: &mut Window, cx: &mut App) {
    let pending = Some((window_id(window), control.into()));
    cx.default_global::<FocusRequests>().pending = pending;
    window.refresh();
}

/// Shows the focus rectangle on whatever the host focused in `window`, before
/// any key was pressed there.
pub fn note_focus_arrived(window: &Window, cx: &mut App) {
    let id = window_id(window);
    cx.default_global::<FocusRequests>().arrived = Some(id);
}

/// Drops keyboard focus and any request for it in `window`.
pub fn release_focus(window: &mut Window, cx: &mut App) {
    let id = window_id(window);
    if cx.has_global::<FocusRequests>() {
        let requests = cx.global_mut::<FocusRequests>();
        requests.pending.take_if(|(pending, _)| *pending == id);
        requests.arrived.take_if(|arrived| *arrived == id);
    }
    if window.focused(cx).is_some() {
        window.blur(cx);
    }
}

/// Whether the focus rectangle belongs on the control that owns `handle`.
#[must_use]
pub fn focus_visible(handle: &FocusHandle, window: &Window, cx: &App) -> bool {
    handle.is_focused(window)
        && (window.last_input_was_keyboard()
            || cx
                .try_global::<FocusRequests>()
                .is_some_and(|requests| requests.arrived == Some(window_id(window))))
}

/// Takes the request for `control`, if there is one.
fn take_request(control: &ElementId, window: &Window, cx: &mut App) -> bool {
    let id = window_id(window);
    let matches = cx
        .try_global::<FocusRequests>()
        .and_then(|requests| requests.pending.as_ref())
        .is_some_and(|(pending, key)| *pending == id && key == control);
    if matches {
        cx.global_mut::<FocusRequests>().pending = None;
    }
    matches
}

/// Makes a control reachable with Tab and shows the focus rectangle on it.
///
/// Enter and Space run the control's own click handler.
#[derive(IntoElement)]
pub struct FocusStop {
    control: Stateful<Div>,
    handle: Option<FocusHandle>,
    radius: Pixels,
    margin: Pixels,
}

impl FocusStop {
    /// Wraps `control`, whose corner radius is `radius`.
    #[must_use]
    pub const fn new(control: Stateful<Div>, radius: Pixels) -> Self {
        Self {
            control,
            handle: None,
            radius,
            margin: focus::BUTTON_MARGIN,
        }
    }

    /// Keeps the focus rectangle inside the control, for one whose parent clips.
    #[must_use]
    pub const fn inset(mut self) -> Self {
        self.margin = px(0.0);
        self
    }

    /// Uses a focus handle the caller keeps, for a list with one Tab stop.
    #[must_use]
    pub fn handle(mut self, handle: FocusHandle) -> Self {
        self.handle = Some(handle);
        self
    }
}

impl RenderOnce for FocusStop {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            mut control,
            handle,
            radius,
            margin,
        } = self;
        let Some(id) = control.interactivity().element_id.clone() else {
            return control;
        };
        let handle = handle
            .unwrap_or_else(|| {
                window
                    .use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle())
                    .read(cx)
                    .clone()
            })
            .tab_stop(true);
        if take_request(&id, window, cx) {
            let target = handle.clone();
            window.defer(cx, move |window, cx| {
                note_focus_arrived(window, cx);
                target.focus(window, cx);
            });
        }
        let visible = focus_visible(&handle, window, cx);
        control
            .track_focus(&handle)
            // The page keeps the keyboard when the pointer presses the control.
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .when(visible, |control| {
                control.child(FocusRing::new(radius).margin(margin, margin))
            })
    }
}
