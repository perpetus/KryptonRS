/// Messages for media.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaText {
    MediaPlay,
    MediaPause,
    MediaPrevious,
    MediaNext,
    MediaMute,
    MediaUnmute,
    MediaPictureInPicture,
    MediaClose,
    MediaFocus,
    MediaMicrophone,
    MediaCamera,
    MediaSeek,
    MediaTimeShort,
    MediaTimeHours,
}

impl MediaText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::MediaPlay => "media-play",
            Self::MediaPause => "media-pause",
            Self::MediaPrevious => "media-previous",
            Self::MediaNext => "media-next",
            Self::MediaMute => "media-mute",
            Self::MediaUnmute => "media-unmute",
            Self::MediaPictureInPicture => "media-picture-in-picture",
            Self::MediaClose => "media-close",
            Self::MediaFocus => "media-focus",
            Self::MediaMicrophone => "media-microphone",
            Self::MediaCamera => "media-camera",
            Self::MediaSeek => "media-seek",
            Self::MediaTimeShort => "media-time-short",
            Self::MediaTimeHours => "media-time-hours",
        }
    }
}
