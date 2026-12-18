use crate::{
    core::{ids::FolderId, result::Result},
    model::folder::Folder,
    state::{
        folder_state::FolderState,
        store::{Changes, Dirty, Store},
    },
};

impl Store {
    /// Loads a fixture folder catalog atomically. Live browser publication is incremental.
    pub fn set_folders(&mut self, folders: Vec<Folder>) -> Result<Changes> {
        if self.folders.folders() == folders {
            return Ok(Changes::EMPTY);
        }
        let folders = FolderState::from_catalog(folders)?;
        self.tabs.reconcile_folders(&folders);
        self.folders = folders;
        Ok(Dirty::Tabs.into())
    }

    /// Updates or inserts a folder at its stable position in the catalog.
    pub fn upsert_folder(&mut self, folder: Folder) -> Result<Changes> {
        self.folders.upsert(folder)?;
        Ok(Dirty::Tabs.into())
    }

    /// Removes one folder subtree and detaches its tabs without moving them.
    pub fn remove_folder(&mut self, id: FolderId) -> Result<Changes> {
        self.folders.remove(id, &mut self.tabs)?;
        Ok(Dirty::Tabs.into())
    }
}
