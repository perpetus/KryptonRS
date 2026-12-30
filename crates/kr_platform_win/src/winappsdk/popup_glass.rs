//! Liquid glass on top of a popup's system backdrop.
//!
//! The glass lies inside the backdrop's visual, so it shares its place, its
//! clip, its entrance and its way out. The backdrop stays beneath it for the
//! first moments and for places where the page has no pixels.

use std::{ffi::c_void, sync::PoisonError};

use gpui::App;
use kr_ui::{Appearance, Glass};
use windows::{Win32::Foundation::HWND, core::Interface as _};

use super::backdrop::BackdropSurfaceInner;
use crate::glass::{GlassLook, GlassPlace, GlassSurface};

/// A popup's glass and how it looks.
pub(super) struct PopupGlass {
    surface: GlassSurface,
    look: GlassLook,
}

impl BackdropSurfaceInner {
    /// Adds, restyles or removes the glass after a change of theme, material
    /// or backdrop.
    pub(crate) fn sync_glass(&mut self, cx: &mut App) {
        let theme = kr_ui::theme_for_window(self.theme_owner, cx);
        let dark = theme.appearance == Appearance::Dark;
        let wanted = self
            .config
            .glass
            .filter(|_| theme.glass == Glass::Quality && self.is_backdrop_active());
        let look = wanted.map(|preset| GlassLook { preset, dark });
        match (look, &mut self.glass) {
            (Some(look), Some(glass)) => glass.look = look,
            (Some(look), None) => {
                self.glass = GlassSurface::new(self.window(), cx)
                    .map(|surface| PopupGlass { surface, look });
            }
            (None, _) => self.glass = None,
        }
        let mut state = self
            .target_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if state.glass != self.glass.is_some() {
            state.glass = self.glass.is_some();
            state.apply_geometry_if_hosted();
        }
        drop(state);
        self.place_glass();
    }

    /// Keeps the glass on the popup's card.
    pub(crate) fn place_glass(&self) {
        let Some(glass) = &self.glass else {
            return;
        };
        let state = self
            .target_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(parent) = state.host.as_ref().and_then(|host| host.visual.cast().ok()) else {
            return;
        };
        let rect = state.content_rect;
        let (width, height) = (
            rect.width_px.max(1).cast_unsigned(),
            rect.height_px.max(1).cast_unsigned(),
        );
        let place = GlassPlace {
            x: rect.x_px,
            y: rect.y_px,
            width,
            height,
            corner_radius: (state.corner_radius_dip * state.scale_factor)
                .min(width.min(height) as f32 * 0.5),
            scale: state.scale_factor,
        };
        let origin = state.visual_offset_px;
        drop(state);
        glass.surface.update(&parent, origin, place, glass.look);
    }

    fn window(&self) -> HWND {
        let state = self
            .target_state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        HWND(state.hwnd_raw as *mut c_void)
    }
}
