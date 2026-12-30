//! The light that glass catches along its edges where the interface draws it.

use gpui::px;

use crate::look::RimLight;

/// Edge light for popups and for controls that never move.
#[derive(Clone, Copy, Debug)]
pub struct GlassTokens {
    pub popup_light: RimLight,
    pub popup_dark: RimLight,
    pub control_light: RimLight,
    pub control_dark: RimLight,
}

pub const GLASS: GlassTokens = GlassTokens {
    popup_light: RimLight {
        line: 0.85,
        depth: px(2.0),
        glow: 0.35,
    },
    popup_dark: RimLight {
        line: 0.32,
        depth: px(2.0),
        glow: 0.10,
    },
    control_light: RimLight {
        line: 0.90,
        depth: px(1.0),
        glow: 0.35,
    },
    control_dark: RimLight {
        line: 0.26,
        depth: px(1.0),
        glow: 0.08,
    },
};
