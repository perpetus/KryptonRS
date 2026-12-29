//! What the preview knows about the file on screen, and how large it shows it.

use std::sync::Arc;

use gpui::{App, RenderImage, SharedString, Window};
use kr_core::{
    core::{
        geometry::Rect,
        ids::{ImageId, LibraryItemId},
    },
    layout::media_preview::{centered, fit_picture, fit_video},
    metrics::media_preview::ICON_SIDE,
    model::library::{LibraryItem, LibraryItemFlag},
    presentation::library::media_files::{MediaAge, media_age},
};
use kr_i18n::t;

use super::super::tile::natural_size;
use crate::{ShellSession, library_calendar, session::library::now_unix_seconds};

#[derive(Clone)]
pub(super) struct ShownFile {
    pub(super) id: LibraryItemId,
    pub(super) title: SharedString,
    /// How long ago the file changed.
    pub(super) age: Option<SharedString>,
    pub(super) path: SharedString,
    /// The app that opens the file.
    pub(super) opener: SharedString,
    pub(super) video: bool,
    /// The browser can play it.
    pub(super) plays: bool,
    /// The picture is the file's icon.
    icon: bool,
    large: Option<Arc<RenderImage>>,
    /// The picture from the grid.
    small: Option<Arc<RenderImage>>,
}

impl ShownFile {
    pub(super) fn new(
        item: &LibraryItem,
        large: Option<ImageId>,
        session: &ShellSession,
        cx: &App,
    ) -> Self {
        let picture = |image: Option<ImageId>| image.and_then(|image| session.resolve_image(image));
        Self {
            id: item.id,
            title: item.title.clone().into(),
            age: age_text(item.time_ms, cx),
            path: item.file_path.clone().into(),
            opener: item.opener.clone().into(),
            video: item.flags.has(LibraryItemFlag::Video),
            plays: item.flags.has(LibraryItemFlag::Plays),
            icon: item.flags.has(LibraryItemFlag::File),
            large: picture(large),
            small: picture(item.image),
        }
    }

    pub(super) fn picture(&self) -> Option<&Arc<RenderImage>> {
        self.large.as_ref().or(self.small.as_ref())
    }

    /// The size of the grid's picture.
    pub(super) fn grid_size(&self, window: &Window) -> (f32, f32) {
        self.small
            .as_ref()
            .or(self.large.as_ref())
            .map_or((0.0, 0.0), |picture| natural_size(picture, window))
    }

    /// Where `room` shows the picture. `tile` is the longest side that a
    /// picture has in the grid.
    pub(super) fn picture_in(&self, room: Rect, tile: f32, window: &Window) -> Rect {
        let Some(picture) = self.picture() else {
            return if self.plays {
                self.player_in(room, window)
            } else {
                centered((ICON_SIDE, ICON_SIDE), room)
            };
        };
        let size = natural_size(picture, window);
        let available = (room.width, room.height);
        let fitted = if self.icon {
            fit_video(
                Some(size),
                (ICON_SIDE.min(room.width), ICON_SIDE.min(room.height)),
            )
        } else if self.video || (self.large.is_none() && size.0.max(size.1) >= tile - 1.0) {
            // The grid's picture stands in for a large one of the same shape.
            fit_video(Some(size), available)
        } else {
            fit_picture(size, available)
        };
        centered(fitted, room)
    }

    /// Where `room` plays the video.
    pub(super) fn player_in(&self, room: Rect, window: &Window) -> Rect {
        let still = self
            .picture()
            .filter(|_| !self.icon)
            .map(|picture| natural_size(picture, window));
        centered(fit_video(still, (room.width, room.height)), room)
    }
}

fn age_text(time_ms: i64, cx: &App) -> Option<SharedString> {
    let calendar = library_calendar(cx)?;
    let day = |seconds: i64| {
        calendar
            .local_date(seconds)
            .map(kr_core::presentation::library::dates::CivilDate::days_since_epoch)
    };
    let age = media_age(day(now_unix_seconds())? - day(time_ms.div_euclid(1000))?);
    Some(match age {
        MediaAge::Today => t!("library-today"),
        MediaAge::Yesterday => t!("library-yesterday"),
        MediaAge::Days(count) => t!("library-days-ago", count = count),
        MediaAge::Weeks(count) => t!("library-weeks-ago", count = count),
    })
}
