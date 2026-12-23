//! Where the system takes the pointer for the window buttons that a joined
//! toolbar draws.

use crate::core::geometry::Rect;

/// Minimize, maximize and close, each with up to two targets.
pub type WindowButtonTargets = [[Rect; 2]; 3];

/// Grows the drawn buttons up to the window's top edge, and close into the
/// window's corner, without moving what is drawn.
#[must_use]
pub fn window_button_targets(
    buttons: [Rect; 3],
    client: Rect,
    toolbar: Rect,
    scale: f32,
) -> WindowButtonTargets {
    let mut targets = buttons.map(|button| {
        let target = if button.is_empty() {
            Rect::default()
        } else {
            Rect {
                y: client.y,
                height: button.bottom() - client.y,
                ..button
            }
        };
        [target, Rect::default()]
    });
    let [_, _, close] = buttons;
    if close.is_empty() {
        return targets;
    }

    let pixel = if scale > 0.0 { 1.0 / scale } else { 1.0 };
    let mut right = close.right();
    let mut beyond_close = None;
    for (button, target) in buttons.iter().zip(&mut targets).take(2) {
        if button.right() > right {
            right = button.right();
            beyond_close = Some(target);
        }
    }
    let mirrored = beyond_close.is_some();
    if let Some([target, below]) = beyond_close
        && right > client.right() - pixel
    {
        // A square, mirrored bar can put minimize in the corner. The corner
        // pixel stays with close.
        *below = target.inset_edges(0.0, pixel, 0.0, 0.0);
        right = client.right() - pixel;
        target.width = right - target.x;
        target.height = pixel;
    }
    if right < client.right() {
        // Above the other controls when close isn't the last one.
        let height = if mirrored {
            (toolbar.y - client.y).max(pixel)
        } else {
            close.bottom() - client.y
        };
        let [_, _, [_, corner]] = &mut targets;
        *corner = Rect {
            x: right,
            y: client.y,
            width: client.right() - right,
            height,
        };
    }
    targets
}
