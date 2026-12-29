//! Closes tool windows, such as Settings, that stay hidden.
//!
//! Where the host hides them, a hidden one opens again at once. It also keeps
//! its drawing buffers and everything it shows, so after a while without use
//! the window closes, and the next opening creates it anew.

use std::time::Duration;

use gpui::{Context, Task};

/// How long a hidden tool window is kept.
const KEPT: Duration = Duration::from_secs(60);

/// Runs `close` once the window has stayed hidden for that long. Dropping the
/// task, as showing the window does, calls it off.
pub(crate) fn close_later<T: 'static>(
    cx: &Context<T>,
    close: impl FnOnce(&mut T, &mut Context<T>) + 'static,
) -> Task<()> {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(KEPT).await;
        drop(this.update(cx, close));
    })
}
