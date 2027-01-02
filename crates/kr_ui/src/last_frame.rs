//! Makes sure that a motion drawn frame by frame reaches its end.
//!
//! Each of its frames asks for the next one. A system that drops such a
//! request, because the window was covered or the computer busy, would leave
//! the content where the last frame had it: a little too large or too small,
//! with blurry text, until something else draws the window.

use std::time::Duration;

use gpui::{App, Window};

/// A frame at a slow display, so that the motion is over by then.
const MARGIN: Duration = Duration::from_millis(40);

/// Draws `window` once more when a motion that ends `after` this is over.
pub fn ensure(after: Duration, window: &Window, cx: &App) {
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(after + MARGIN).await;
        drop(handle.update(cx, |_, window, _| window.refresh()));
    })
    .detach();
}
