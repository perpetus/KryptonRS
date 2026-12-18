//! Shared browser-decoded [`RenderImage`] cache keyed by `(ImageId, generation)`.

use std::{collections::HashMap, sync::Arc, time::Duration};

use gpui::{ImageFrame, RenderImage};
use kr_core::{core::ids::ImageId, state::image_store::ImageStore};

/// Browser-decoded image cache keyed by `(ImageId, generation)`.
#[derive(Default)]
pub(crate) struct StoreImageCache {
    entries: HashMap<ImageId, (u32, Arc<RenderImage>)>,
}

impl StoreImageCache {
    /// Drops all cached bitmaps when the owning popup closes.
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    /// Removes entries invalidated by [`ImageStore::dropped`] or no longer in `store`.
    pub(crate) fn reconcile(&mut self, store: &ImageStore) {
        for dropped_id in store.dropped() {
            self.entries.remove(dropped_id);
        }
        self.entries.retain(|id, _| store.find(*id).is_some());
    }

    /// Resolves `id` from `store`, decoding a BGRA [`RenderImage`] on cache
    /// miss or generation change.
    pub(crate) fn resolve(&mut self, id: ImageId, store: &ImageStore) -> Option<Arc<RenderImage>> {
        let image = store.find(id)?;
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
