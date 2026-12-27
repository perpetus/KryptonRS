//! Placement of module-owned Wayland chrome.

use std::{io, num::NonZeroIsize, ptr::NonNull};

use gpui::Bounds;

use super::{BASE_DPI, NativeWindow, runtime};

pub(crate) mod hosted_window {
    use std::io;

    use gpui::{Bounds, Pixels, WindowBackgroundAppearance, WindowOptions};

    use super::{NativeWindow, runtime};

    /// Creates a chrome surface on the currently registered native parent.
    pub(crate) fn hosted_options(
        frame: NativeWindow,
        bounds: Bounds<Pixels>,
    ) -> io::Result<WindowOptions> {
        let parent =
            runtime::roles(frame).ok_or_else(|| io::Error::other("Wayland parent is detached"))?;
        Ok(WindowOptions {
            native_child_parent: Some(parent.key()),
            window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
            // The browser paints the backdrop below, and the page shows
            // through a reveal's shadow margin and the window's round corners.
            window_background: WindowBackgroundAppearance::Transparent,
            focus: false,
            // Only the browser's own window is ever active, so the default
            // limit for the others would hold every surface at 30 fps.
            inactive_frame_interval: None,
            titlebar: None,
            ..WindowOptions::default()
        })
    }
}

pub(crate) fn window_dpi(_window: NativeWindow) -> u32 {
    BASE_DPI
}

pub(crate) fn window_visible(window: NativeWindow) -> bool {
    runtime::roles(window).is_some()
}

pub(crate) fn hide_window(window: NativeWindow) {
    set_visible(window, false);
}

pub(crate) fn show_surface(window: NativeWindow) {
    set_visible(window, true);
}

fn set_visible(window: NativeWindow, visible: bool) {
    if let (Some(host), NativeWindow::Wayland(surface)) = (runtime::native_host(), window) {
        host.set_child_visible(surface, visible);
    }
}

/// Lets the pointer through a card that only shows something. The region lasts
/// across hides, and a card with controls narrows it to itself afterwards.
pub(crate) fn configure_notification_popup(window: &gpui::Window, interactive: bool) {
    window.set_anchored_popup_hit_bounds((!interactive).then(Bounds::default));
}

/// The browser window that a tool window stays above.
pub(crate) fn tool_window_parent(frame: NativeWindow) -> Option<NonZeroIsize> {
    runtime::roles(frame).map(super::abi::Roles::key)
}

/// Stacks the bars of one browser window, given from the highest to the lowest.
pub(crate) fn stack_surfaces(
    frame: NativeWindow,
    surfaces: impl Iterator<Item = NativeWindow>,
) -> io::Result<()> {
    let (Some(host), Some(parent)) = (runtime::native_host(), runtime::roles(frame)) else {
        return Ok(());
    };
    let mut order = [NonNull::dangling(); 6];
    let mut first = order.len();
    for surface in surfaces {
        if let NativeWindow::Wayland(surface) = surface
            && let Some(before) = first.checked_sub(1)
            && let Some(slot) = order.get_mut(before)
        {
            *slot = surface;
            first = before;
        }
    }
    host.stack_children(parent.key(), order.get(first..).unwrap_or_default())
        .map_err(io::Error::other)
}

pub(crate) fn place_popup_anchor(window: NativeWindow, _left: i32, _top: i32) -> io::Result<()> {
    place_surface_dips(window, -1., -1., 1., 1.)?;
    show_surface(window);
    Ok(())
}

pub(crate) fn popup_parent_origin(
    window: &gpui::Window,
    _child: NativeWindow,
    _frame: NativeWindow,
) -> Option<(f32, f32)> {
    let origin = window.bounds().origin;
    Some((origin.x.into(), origin.y.into()))
}

pub(crate) fn place_surface_dips(
    window: NativeWindow,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
) -> io::Result<()> {
    let (Some(host), NativeWindow::Wayland(surface)) = (runtime::native_host(), window) else {
        return Err(io::Error::other("Wayland child is detached"));
    };
    host.set_child_bounds(
        surface,
        Bounds::new(
            gpui::point(gpui::px(left), gpui::px(top)),
            gpui::size(gpui::px(width), gpui::px(height)),
        ),
    )
    .map_err(io::Error::other)
}
