//! The Media section's large preview and its folder choice.

use crate::core::ids::{ImageId, LibraryItemId};

/// One file shown large over the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MediaPreview {
    pub item: LibraryItemId,
    /// The browser sent its picture, or said that there is none.
    pub answered: bool,
    pub image: Option<ImageId>,
}

impl MediaPreview {
    pub(crate) const fn new(item: LibraryItemId) -> Self {
        Self {
            item,
            answered: false,
            image: None,
        }
    }
}

/// The folders that the user limited the section to. None means all of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaFolders(Vec<String>);

impl MediaFolders {
    #[must_use]
    pub fn contains(&self, key: &str) -> bool {
        self.0.iter().any(|chosen| chosen == key)
    }

    /// Adds or removes one folder.
    pub(crate) fn toggle(&mut self, key: String) {
        if self.contains(&key) {
            self.0.retain(|chosen| *chosen != key);
        } else {
            self.0.push(key);
        }
    }
}
