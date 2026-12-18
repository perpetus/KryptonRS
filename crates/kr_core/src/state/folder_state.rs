use std::collections::{HashMap, HashSet};

use crate::core::{
    ids::FolderId,
    result::{Error, ErrorCode, Result},
};
use crate::model::folder::{Folder, MAX_FOLDER_DEPTH};
use crate::state::tabs::TabsState;

/// The browser's folder hierarchy and its stable order of publication.
#[derive(Debug, Default)]
pub struct FolderState {
    folders: Vec<Folder>,
    index: HashMap<FolderId, usize>,
}

impl FolderState {
    /// Validates a complete catalog before changing the caller's folder state.
    pub(super) fn from_catalog(folders: Vec<Folder>) -> Result<Self> {
        let mut index = HashMap::with_capacity(folders.len());
        for (position, folder) in folders.iter().enumerate() {
            validate_folder(folder)?;
            if index.insert(folder.id, position).is_some() {
                return Err(Error::new(ErrorCode::InvalidArgument, "Duplicate folder"));
            }
        }
        let state = Self { folders, index };
        if !state
            .folders
            .iter()
            .all(|folder| valid_hierarchy(folder, |id| state.find(id)))
        {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Invalid folder hierarchy",
            ));
        }
        Ok(state)
    }

    /// Folders in browser publication order.
    #[must_use]
    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }

    /// The current position for a folder.
    #[must_use]
    pub fn index_of(&self, id: FolderId) -> Option<usize> {
        self.index.get(&id).copied()
    }

    /// A borrowed folder from the current hierarchy.
    #[must_use]
    pub fn find(&self, id: FolderId) -> Option<&Folder> {
        self.index_of(id).and_then(|index| self.folders.get(index))
    }

    /// Rejects a move if it would invalidate the folder or any descendant.
    #[expect(
        clippy::indexing_slicing,
        reason = "The index was resolved against the same folder collection"
    )]
    pub fn upsert(&mut self, value: Folder) -> Result {
        validate_folder(&value)?;
        let resolve = |id| {
            if id == value.id {
                Some(&value)
            } else {
                self.find(id)
            }
        };
        if !valid_hierarchy(&value, resolve) {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Invalid folder hierarchy",
            ));
        }
        if self
            .folders
            .iter()
            .any(|folder| folder.id != value.id && !valid_hierarchy(folder, resolve))
        {
            return Err(Error::new(
                ErrorCode::InvalidArgument,
                "Invalid descendant hierarchy",
            ));
        }
        if let Some(index) = self.index_of(value.id) {
            self.folders[index] = value;
        } else {
            self.index.insert(value.id, self.folders.len());
            self.folders.push(value);
        }
        Ok(())
    }

    /// Removes a subtree and detaches its tabs without moving them.
    pub fn remove(&mut self, id: FolderId, tabs: &mut TabsState) -> Result {
        if self.find(id).is_none() {
            return Err(Error::new(ErrorCode::NotFound, "Unknown folder"));
        }
        let removed: HashSet<_> = self
            .folders
            .iter()
            .filter(|folder| {
                let mut current = Some(folder.id);
                for _ in 0..MAX_FOLDER_DEPTH {
                    let Some(ancestor) = current else { break };
                    if ancestor == id {
                        return true;
                    }
                    current = self.find(ancestor).and_then(|parent| parent.parent);
                }
                false
            })
            .map(|folder| folder.id)
            .collect();
        tabs.clear_folders(&removed);
        self.folders.retain(|folder| !removed.contains(&folder.id));
        self.index.clear();
        self.index.extend(
            self.folders
                .iter()
                .enumerate()
                .map(|(index, folder)| (folder.id, index)),
        );
        Ok(())
    }
}

fn validate_folder(value: &Folder) -> Result {
    if value.space.is_none()
        || value.name.trim_matches([' ', '\t', '\r', '\n']).is_empty()
        || value.name.contains('\0')
        || value.glyph.contains('\0')
    {
        return Err(Error::new(ErrorCode::InvalidArgument, "Invalid folder"));
    }
    Ok(())
}

fn valid_hierarchy<'a>(item: &'a Folder, resolve: impl Fn(FolderId) -> Option<&'a Folder>) -> bool {
    let mut current = item;
    for _ in 0..MAX_FOLDER_DEPTH {
        let Some(parent) = current.parent else {
            return true;
        };
        let Some(folder) = resolve(parent) else {
            return false;
        };
        if folder.space != item.space {
            return false;
        }
        current = folder;
    }
    false
}
