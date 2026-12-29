//! The Media section's large preview.

use crate::{
    core::ids::{ImageId, LibraryItemId},
    model::library::LibrarySection,
    presentation::library::media_files::{media_files, media_neighbors},
    state::{
        media_preview::MediaPreview,
        store::{Changes, Dirty, Store, change},
    },
};

impl Store {
    fn media_shown(&self) -> bool {
        self.library.open && self.library.section == LibrarySection::Media
    }

    /// Shows one of the section's files large.
    pub fn open_media_preview(&mut self, item: LibraryItemId) -> Changes {
        let changed = self.media_shown()
            && self
                .library
                .media_preview
                .is_none_or(|preview| preview.item != item)
            && media_files(&self.library).any(|(_, file)| file.id == item);
        if changed {
            self.library.media_preview = Some(MediaPreview::new(item));
        }
        change(Dirty::Library, changed)
    }

    /// Shows the file after or before the open one, if there is one.
    pub fn step_media_preview(&mut self, forward: bool) -> Changes {
        let Some(preview) = self.library.media_preview else {
            return Changes::EMPTY;
        };
        let (previous, next) = media_neighbors(&self.library, preview.item);
        (if forward { next } else { previous })
            .map_or(Changes::EMPTY, |item| self.open_media_preview(item))
    }

    pub fn close_media_preview(&mut self) -> Changes {
        change(Dirty::Library, self.library.media_preview.take().is_some())
    }

    /// Takes the browser's large picture. One for another file is late.
    pub fn set_media_preview_image(
        &mut self,
        item: LibraryItemId,
        image: Option<ImageId>,
    ) -> Changes {
        let Some(preview) = self
            .library
            .media_preview
            .as_mut()
            .filter(|preview| preview.item == item)
        else {
            return Changes::EMPTY;
        };
        let changed = !preview.answered || preview.image != image;
        preview.answered = true;
        preview.image = image;
        change(Dirty::Library, changed)
    }
}
