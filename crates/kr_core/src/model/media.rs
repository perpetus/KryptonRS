use crate::core::{
    flags::{Flag, Flags},
    ids::{ImageId, MediaId, TabId},
};

/// Media playback, capture, and control availability.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum MediaFlag {
    Playing = 1 << 0,
    Muted = 1 << 1,
    CanPlayPause = 1 << 2,
    CanPrevious = 1 << 3,
    CanNext = 1 << 4,
    CanSeek = 1 << 5,
    CanPictureInPicture = 1 << 6,
    PictureInPicture = 1 << 7,
    Sharing = 1 << 8,
    MicrophoneMuted = 1 << 9,
    CameraMuted = 1 << 10,
    CanToggleMicrophone = 1 << 11,
    CanToggleCamera = 1 << 12,
}

impl Flag for MediaFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// Intent for a browser media session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum MediaCommand {
    PlayPause,
    Previous,
    Next,
    ToggleMute,
    TogglePictureInPicture,
    Close,
    Focus,
    ToggleMicrophone,
    ToggleCamera,
}

/// A browser session shared by the sidebar and Library.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaSession {
    pub id: MediaId,
    pub tab: Option<TabId>,
    pub flags: Flags<MediaFlag>,
    pub title: String,
    pub artist: String,
    pub icon: Option<ImageId>,
    pub position: f64,
    pub duration: f64,
    pub playback_rate: f64,
}
