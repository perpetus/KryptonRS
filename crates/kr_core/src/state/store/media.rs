use crate::{
    core::{ids::MediaId, result::Result},
    model::media::{MediaCommand, MediaFlag, MediaSession},
    state::store::{Changes, Dirty, Store},
};

impl Store {
    /// Publishes one playback or capture session, keeping its reveal state by ID.
    pub fn upsert_media_session(&mut self, session: MediaSession) -> Result<Changes> {
        self.library.upsert_media(session)?;
        Ok(Dirty::Library.into())
    }

    /// Removes one session and invalidates any pending reveal.
    pub fn remove_media_session(&mut self, id: MediaId) -> Result<Changes> {
        self.library.remove_media(id)?;
        Ok(Dirty::Library.into())
    }

    /// Arms one delayed reveal while playback continues. The shell supplies the deadline.
    #[must_use]
    pub fn begin_media_reveal(&mut self, id: MediaId) -> Option<u64> {
        let generation = self.library.revision;
        let entry = self.library.find_media_mut(id)?;
        if entry.revealed || entry.reveal_pending || !entry.value.flags.has(MediaFlag::Playing) {
            return None;
        }
        entry.reveal_pending = true;
        entry.reveal_generation = generation;
        Some(generation)
    }

    /// Commits the original reveal only if no intervening update invalidated it.
    #[must_use]
    pub fn finish_media_reveal(&mut self, id: MediaId, generation: u64) -> Changes {
        let Some(entry) = self.library.find_media_mut(id) else {
            return Changes::EMPTY;
        };
        if !entry.reveal_pending || entry.reveal_generation != generation {
            return Changes::EMPTY;
        }
        entry.reveal_pending = false;
        entry.revealed = entry.value.flags.has(MediaFlag::Playing);
        Dirty::Library.into()
    }

    /// Checks the latest playback capabilities before sending a browser command.
    #[must_use]
    pub fn can_send_media_command(&self, id: MediaId, command: MediaCommand) -> bool {
        let Some(entry) = self.library.find_media(id) else {
            return false;
        };
        let required = match command {
            MediaCommand::PlayPause => MediaFlag::CanPlayPause,
            MediaCommand::Previous => MediaFlag::CanPrevious,
            MediaCommand::Next => MediaFlag::CanNext,
            MediaCommand::TogglePictureInPicture => MediaFlag::CanPictureInPicture,
            MediaCommand::ToggleMicrophone => MediaFlag::CanToggleMicrophone,
            MediaCommand::ToggleCamera => MediaFlag::CanToggleCamera,
            MediaCommand::ToggleMute | MediaCommand::Close | MediaCommand::Focus => return true,
        };
        entry.value.flags.has(required)
    }

    /// Clamps a seek request against the current duration and capabilities.
    #[must_use]
    pub fn media_seek_target(&self, id: MediaId, seconds: f64) -> Option<f64> {
        let entry = self.library.find_media(id)?;
        (seconds.is_finite() && entry.value.flags.has(MediaFlag::CanSeek))
            .then(|| seconds.clamp(0.0, entry.value.duration))
    }
}
