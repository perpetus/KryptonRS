//! Subtract measured controls from the shared window move areas.

use crate::core::geometry::Rect;

/// Reusable buffers for window move regions and their intermediate splits.
#[derive(Debug, Default)]
pub struct DragRegions {
    regions: Vec<Rect>,
    scratch: Vec<Rect>,
}

impl DragRegions {
    /// Intersect each control with each region and keep the pieces in
    /// top, bottom, left, right order, reusing both buffers.
    #[must_use]
    pub fn update(&mut self, draggable: &[Rect], controls: &[Rect]) -> &[Rect] {
        self.regions.clear();
        self.regions.extend(
            draggable
                .iter()
                .copied()
                .filter(|region| !region.is_empty()),
        );

        for &control in controls.iter().filter(|control| !control.is_empty()) {
            self.scratch.clear();
            let control_right = control.right();
            let control_bottom = control.bottom();
            for &region in &self.regions {
                let region_right = region.right();
                let region_bottom = region.bottom();
                let left = region.x.max(control.x);
                let top = region.y.max(control.y);
                let right = region_right.min(control_right);
                let bottom = region_bottom.min(control_bottom);
                if left >= right || top >= bottom {
                    self.scratch.push(region);
                    continue;
                }

                if region.y < top {
                    self.scratch.push(Rect {
                        height: top - region.y,
                        ..region
                    });
                }
                if bottom < region_bottom {
                    self.scratch.push(Rect {
                        y: bottom,
                        height: region_bottom - bottom,
                        ..region
                    });
                }
                let height = bottom - top;
                if region.x < left {
                    self.scratch.push(Rect {
                        y: top,
                        width: left - region.x,
                        height,
                        ..region
                    });
                }
                if right < region_right {
                    self.scratch.push(Rect {
                        x: right,
                        y: top,
                        width: region_right - right,
                        height,
                    });
                }
            }
            std::mem::swap(&mut self.regions, &mut self.scratch);
        }
        &self.regions
    }
}
