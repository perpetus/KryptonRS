//! A straight BGRA texture that one owner redraws and then releases.

use gpui::{Bounds, DevicePixels, DynamicTexture, Size, Window, point};

#[derive(Default)]
pub(super) struct RasterTexture {
    texture: Option<(Size<DevicePixels>, DynamicTexture)>,
}

impl Drop for RasterTexture {
    fn drop(&mut self) {
        if let Some((_, texture)) = self.texture.take() {
            texture.remove();
        }
    }
}

impl RasterTexture {
    /// Uploads one frame, keeping the texture while its size stays the same.
    pub(super) fn upload(
        &mut self,
        size: Size<DevicePixels>,
        bytes: &[u8],
        stride: u32,
        window: &mut Window,
    ) -> Result<DynamicTexture, String> {
        if let Some((previous_size, texture)) = self.texture.take() {
            if size == previous_size {
                let result = window.update_dynamic_texture(
                    texture,
                    Bounds {
                        origin: point(DevicePixels(0), DevicePixels(0)),
                        size,
                    },
                    bytes,
                    stride,
                );
                self.texture = Some((size, texture));
                result.map_err(|error| error.to_string())?;
                return Ok(texture);
            }
            texture.remove();
        }
        let texture = window
            .create_dynamic_texture(size, bytes, stride)
            .map_err(|error| error.to_string())?;
        self.texture = Some((size, texture));
        Ok(texture)
    }
}
