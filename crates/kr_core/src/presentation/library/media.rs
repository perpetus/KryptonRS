//! Sidebar media selection and playback time formatting data.

use crate::core::ids::ImageId;
use crate::metrics::library::{HIDDEN_POSITION_SECONDS, MAX_MEDIA_CARDS};
use crate::model::{
    media::{MediaFlag, MediaSession},
    ui_text::media::MediaText,
};
use crate::state::{library::LibraryState, tabs::TabsState};

/// A visible playback or capture card, with its tab icon fallback.
#[derive(Clone, Copy, Debug)]
pub struct MediaCard<'a> {
    pub value: &'a MediaSession,
    pub icon: Option<ImageId>,
    pub position_visible: bool,
}

/// The newest visible cards appear first. Capture stays visible on the active
/// tab and in picture-in-picture even when normal playback would be hidden.
pub fn media_cards<'a>(
    library: &'a LibraryState,
    tabs: &'a TabsState,
    horizontal: bool,
) -> impl Iterator<Item = MediaCard<'a>> {
    library
        .media()
        .iter()
        .rev()
        .filter_map(move |entry| {
            let value = &entry.value;
            let sharing = value.flags.has(MediaFlag::Sharing);
            if !entry.revealed
                || (!sharing
                    && (value.flags.has(MediaFlag::PictureInPicture)
                        || (!horizontal && value.tab == tabs.active())))
            {
                return None;
            }
            let icon = value.icon.or_else(|| {
                value
                    .tab
                    .and_then(|id| tabs.find(id))
                    .and_then(|tab| tab.favicon)
            });
            Some(MediaCard {
                value,
                icon,
                position_visible: !sharing && value.duration < HIDDEN_POSITION_SECONDS,
            })
        })
        .take(MAX_MEDIA_CARDS)
}

/// Components of a rounded-up elapsed time. The view zero-pads seconds and,
/// when an hour is shown, minutes before passing them to the Fluent pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MediaTime {
    pub hours: u64,
    pub minutes: u64,
    pub seconds: u64,
}

impl MediaTime {
    /// Distinguish the short and hour-long clock patterns.
    #[must_use]
    pub const fn text(self) -> MediaText {
        if self.hours == 0 {
            MediaText::MediaTimeShort
        } else {
            MediaText::MediaTimeHours
        }
    }
}

/// Round up positive finite playback times and display zero for missing data.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "The source rounds elapsed time up to a whole second"
)]
pub fn media_time(seconds: f64) -> MediaTime {
    let total = if seconds.is_finite() && seconds > 0.0 {
        seconds.ceil() as u64
    } else {
        0
    };
    MediaTime {
        hours: total / 3600,
        minutes: (total % 3600) / 60,
        seconds: total % 60,
    }
}
