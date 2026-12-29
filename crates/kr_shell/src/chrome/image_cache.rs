//! Shared browser-decoded [`RenderImage`] cache keyed by `(ImageId, generation)`.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use gpui::{ImageFrame, RenderImage};
use kr_core::{
    core::ids::ImageId,
    state::image_store::{ImageChanges, ImageStore},
};

/// Browser-decoded image cache keyed by `(ImageId, generation)`.
#[derive(Default)]
pub(crate) struct StoreImageCache {
    entries: HashMap<ImageId, (u32, Arc<RenderImage>)>,
    /// Images a view asked for before the browser sent them.
    awaited: HashSet<ImageId>,
}

impl StoreImageCache {
    /// Removes entries that are no longer in `store`.
    pub(crate) fn reconcile(&mut self, store: &ImageStore) {
        self.entries.retain(|id, _| store.find(*id).is_some());
    }

    /// Follows `changes` and tells whether a view has something new to draw.
    ///
    /// The browser sends an image before anything refers to it and drops it after nothing does,
    /// so nearly every change waits for the record that shows it.
    pub(crate) fn follow(&mut self, changes: &ImageChanges) -> bool {
        for id in &changes.dropped {
            self.entries.remove(id);
            self.awaited.remove(id);
        }
        let mut awaited = false;
        for id in &changes.sent {
            awaited |= self.awaited.remove(id);
        }
        awaited || changes.replaced
    }

    /// Resolves `id` from `store`, decoding a BGRA [`RenderImage`] on cache
    /// miss or generation change.
    pub(crate) fn resolve(&mut self, id: ImageId, store: &ImageStore) -> Option<Arc<RenderImage>> {
        let Some(image) = store.find(id) else {
            self.awaited.insert(id);
            return None;
        };
        if let Some((generation, cached)) = self.entries.get(&id)
            && *generation == image.generation
        {
            return Some(Arc::clone(cached));
        }

        let width = u32::try_from(image.width).ok()?;
        let height = u32::try_from(image.height).ok()?;
        if width == 0 || height == 0 {
            return None;
        }
        let frame =
            ImageFrame::from_bgra(width, height, image.pixels.clone(), Duration::ZERO).ok()?;
        let render_image = Arc::new(RenderImage::from_frames([frame]));
        self.entries
            .insert(id, (image.generation, Arc::clone(&render_image)));
        Some(render_image)
    }
}
