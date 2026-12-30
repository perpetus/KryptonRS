//! How surfaces take part in the liquid glass setting.
//!
//! A popup's live glass is drawn by the platform, beneath the interface. What
//! the interface draws itself is the light along an edge.

use gpui::BoxShadow;

use crate::{Appearance, Theme, control_paint::light_edges, look::RimLight, tokens::glass::GLASS};

/// The glass that a window's surfaces show, after the system had its say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Glass {
    #[default]
    Off,
    /// A lit edge over the usual material.
    Performance,
    /// Popups bend and blur the page beneath them.
    Quality,
}

impl Theme {
    /// Whether switches and sliders carry a glass thumb.
    #[must_use]
    pub fn glass_controls(&self) -> bool {
        self.glass != Glass::Off && !self.system.high_contrast
    }

    /// The light along the upper and lower edges of a steady control. Empty
    /// unless glass is on.
    #[must_use]
    pub fn control_shadows(&self) -> Vec<BoxShadow> {
        let mut shadows = Vec::new();
        if self.glass_controls() {
            let rim = self.by_appearance(GLASS.control_light, GLASS.control_dark);
            light_edges(rim, &mut shadows);
        }
        shadows
    }

    /// The light on a popup's edges, unless live glass lights them itself.
    pub(crate) fn popup_glass_rim(&self) -> Option<RimLight> {
        (self.glass == Glass::Performance && !self.system.high_contrast)
            .then(|| self.by_appearance(GLASS.popup_light, GLASS.popup_dark))
    }

    const fn by_appearance(&self, light: RimLight, dark: RimLight) -> RimLight {
        match self.appearance {
            Appearance::Light => light,
            Appearance::Dark => dark,
        }
    }
}
