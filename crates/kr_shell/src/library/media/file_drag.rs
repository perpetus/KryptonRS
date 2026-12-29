//! Drags one of the section's files out of the browser.

use std::{path::PathBuf, sync::Arc};

use gpui::{App, FileDragPaths, MouseButton, MouseMoveEvent, Pixels, Point, RenderImage, Window};

use crate::{ShellSession, chrome::drag_picture::drag_picture};

/// Whether a press has moved far enough for a drag.
pub(super) fn far_enough(press: Point<Pixels>, event: &MouseMoveEvent, window: &Window) -> bool {
    event.pressed_button == Some(MouseButton::Left)
        && window
            .external_file_drag_threshold()
            .is_some_and(|threshold| {
                (event.position.x - press.x).abs() >= threshold.width
                    || (event.position.y - press.y).abs() >= threshold.height
            })
}

/// Hands the file to the system, with its picture beside the pointer.
pub(super) fn start(
    path: &str,
    picture: Option<&Arc<RenderImage>>,
    session: &ShellSession,
    window: &mut Window,
) -> bool {
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return false;
    }
    let Some(mut drag) = session.host().download_file_drag(window) else {
        return false;
    };
    drag.picture = picture.and_then(|picture| drag_picture(picture, window));
    window.start_external_file_drag(&FileDragPaths::new([(path, false)]), drag)
}

/// A press that can turn into a drag.
#[derive(Clone, Copy, Default)]
pub(super) struct DragPress {
    at: Option<Point<Pixels>>,
    /// The press became a drag, so its release is no click.
    dragged: bool,
}

impl DragPress {
    pub(super) const fn down(&mut self, at: Point<Pixels>) {
        self.at = Some(at);
        self.dragged = false;
    }

    pub(super) const fn up(&mut self) {
        self.at = None;
    }

    /// Whether the press just released was a click.
    pub(super) const fn clicked(&self) -> bool {
        !self.dragged
    }

    /// Starts the drag once the pointer went far enough.
    pub(super) fn moved(
        &mut self,
        event: &MouseMoveEvent,
        path: &str,
        picture: Option<&Arc<RenderImage>>,
        session: &gpui::WeakEntity<ShellSession>,
        window: &mut Window,
        cx: &App,
    ) -> bool {
        let Some(press) = self.at else {
            return false;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.at = None;
            return false;
        }
        if !far_enough(press, event, window) {
            return false;
        }
        self.at = None;
        let Some(session) = session.upgrade() else {
            return false;
        };
        self.dragged = start(path, picture, session.read(cx), window);
        self.dragged
    }
}
