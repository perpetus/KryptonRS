use crate::{
    core::{ids::DownloadId, result::Result},
    model::downloads::{Download, DownloadCommand, DownloadFlag, DownloadState},
    state::{
        library::LibraryState,
        store::{Changes, Dirty, Store},
    },
};

impl Store {
    /// The browser catalogs shared by the sidebar and Library.
    #[must_use]
    pub const fn library(&self) -> &LibraryState {
        &self.library
    }

    /// Publishes one download in place. A new ID appends in browser order.
    pub fn upsert_download(&mut self, download: Download) -> Result<Changes> {
        self.library.upsert_download(download)?;
        Ok(Dirty::Library.into())
    }

    /// Removes one download while preserving the remaining order.
    pub fn remove_download(&mut self, id: DownloadId) -> Result<Changes> {
        self.library.remove_download(id)?;
        Ok(Dirty::Library.into())
    }

    /// Checks whether the browser can receive a command for the current record.
    #[must_use]
    pub fn can_send_download_command(&self, id: DownloadId, command: DownloadCommand) -> bool {
        self.library
            .find_download(id)
            .is_some_and(|entry| match command {
                DownloadCommand::Open => {
                    entry.state != DownloadState::InProgress
                        || entry.flags.has(DownloadFlag::Blocked)
                }
                DownloadCommand::Remove => entry.can_remove(),
                DownloadCommand::Cancel | DownloadCommand::ShowInFolder => true,
            })
    }
}
