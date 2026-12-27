//! Native parentage and GPUI options for embedded chrome surfaces.

use std::{io, num::NonZeroIsize};

use gpui::{Bounds, Pixels, WindowBackgroundAppearance, WindowBounds, WindowOptions};
use windows::Win32::Foundation::HWND;

pub(crate) fn hosted_options(parent: HWND, bounds: Bounds<Pixels>) -> io::Result<WindowOptions> {
    let parent = NonZeroIsize::new(parent.0 as isize)
        .ok_or_else(|| io::Error::other("a hosted surface requires a native parent"))?;
    Ok(WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        native_child_parent: Some(parent),
        topmost_direct_composition: true,
        // Hosted surfaces are transparent like KryptonUI's islands: the host
        // paints the backdrop below, and a reveal's shadow margin shows the
        // page. An opaque window clears every frame to white.
        window_background: WindowBackgroundAppearance::Transparent,
        focus: false,
        // A child window is never the active window, so the default inactive
        // limit would hold every hosted surface, reveals included, at 30 fps.
        // Islands render every frame they have work for, like the page.
        inactive_frame_interval: None,
        ..WindowOptions::default()
    })
}
