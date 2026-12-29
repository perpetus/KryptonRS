use std::collections::HashMap;

use crate::core::ids::ImageId;

/// Fits a picture that fills a large preview on a display with a high scale.
const MAX_IMAGE_SIDE: usize = 4096;
const BYTES_PER_PIXEL: usize = 4;

/// Validates a browser image's dimensions and returns its required byte extent.
#[must_use]
pub fn image_byte_len(width: usize, height: usize, stride: usize) -> Option<usize> {
    if !(1..=MAX_IMAGE_SIDE).contains(&width) || !(1..=MAX_IMAGE_SIDE).contains(&height) {
        return None;
    }
    let row_bytes = width * BYTES_PER_PIXEL;
    if stride < row_bytes {
        return None;
    }
    stride.checked_mul(height - 1)?.checked_add(row_bytes)
}

/// Tightly packed, premultiplied BGRA pixels.
#[derive(Debug)]
pub struct Image {
    pub id: ImageId,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    /// Changes on every put, even when a dropped ID is reused.
    pub generation: u32,
}

/// Browser-owned images and the IDs awaiting eviction from view caches.
#[derive(Debug, Default)]
pub struct ImageStore {
    images: HashMap<ImageId, Image>,
    dropped: Vec<ImageId>,
    generation: u32,
}

impl ImageStore {
    /// Copies the visible bytes in each row. Invalid input leaves the store intact.
    #[must_use]
    #[expect(
        clippy::indexing_slicing,
        reason = "Stride and required bytes were validated once before copying complete rows"
    )]
    pub fn put(
        &mut self,
        id: ImageId,
        width: usize,
        height: usize,
        stride: usize,
        pixels: &[u8],
    ) -> bool {
        let Some(required) = image_byte_len(width, height, stride) else {
            return false;
        };
        if pixels.len() < required {
            return false;
        }
        let row_bytes = width * BYTES_PER_PIXEL;

        self.generation = self.generation.wrapping_add(1);
        let image = self.images.entry(id).or_insert_with(|| Image {
            id,
            width,
            height,
            pixels: Vec::new(),
            generation: self.generation,
        });
        image.width = width;
        image.height = height;
        image.generation = self.generation;
        image.pixels.clear();
        image.pixels.reserve(row_bytes * height);
        for row in pixels[..required].chunks(stride) {
            image.pixels.extend_from_slice(&row[..row_bytes]);
        }

        // A re-sent ID is live again and must survive pending cache evictions.
        self.dropped.retain(|dropped| *dropped != id);
        true
    }

    /// Removes a live image and records the eviction.
    pub fn drop_image(&mut self, id: ImageId) {
        if self.images.remove(&id).is_some() {
            self.dropped.push(id);
        }
    }

    /// Reads the current image for an ID.
    #[must_use]
    pub fn find(&self, id: ImageId) -> Option<&Image> {
        self.images.get(&id)
    }

    /// IDs dropped since the view last consumed pending evictions.
    #[must_use]
    pub fn dropped(&self) -> &[ImageId] {
        &self.dropped
    }

    /// Clears the evictions after the view consumes them.
    pub fn clear_dropped(&mut self) {
        self.dropped.clear();
    }
}
