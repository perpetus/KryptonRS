//! Metrics and fills of WinUI's default controls, for the surfaces where
//! KryptonUI shows them unstyled (`Themes/generic.xaml`, WinUI 2.7).

use gpui::{Pixels, Rgba, px};

use crate::{Appearance, color::argb};

/// A control value for each appearance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Themed {
    pub light: Rgba,
    pub dark: Rgba,
}

impl Themed {
    #[must_use]
    pub fn get(self, appearance: Appearance) -> Rgba {
        if appearance == Appearance::Dark {
            self.dark
        } else {
            self.light
        }
    }
}

/// `ControlCornerRadius`.
pub const CONTROL_RADIUS: Pixels = px(4.0);
/// Body text and control headers (`ControlContentThemeFontSize`).
pub const TEXT_SIZE: Pixels = px(14.0);
/// Line height of [`TEXT_SIZE`] text.
pub const TEXT_LINE: Pixels = px(19.0);
/// `ControlStrokeColorDefault`.
pub const CONTROL_STROKE: Themed = Themed {
    light: argb(0x0F00_0000),
    dark: argb(0x12FF_FFFF),
};

/// The default `Button` fills.
pub mod button {
    use super::{Themed, argb};

    /// `ControlFillColorDefault`.
    pub const FILL: Themed = Themed {
        light: argb(0xB3FF_FFFF),
        dark: argb(0x0FFF_FFFF),
    };
    /// `ControlFillColorSecondary`.
    pub const HOVER: Themed = Themed {
        light: argb(0x80F9_F9F9),
        dark: argb(0x15FF_FFFF),
    };
    /// `ControlFillColorTertiary`.
    pub const PRESSED: Themed = Themed {
        light: argb(0x4DF9_F9F9),
        dark: argb(0x08FF_FFFF),
    };
}

/// The system focus rectangle: a two-DIP outer and a one-DIP inner line.
pub mod focus {
    use super::{Pixels, Themed, argb, px};

    pub const OUTER_WIDTH: Pixels = px(2.0);
    pub const INNER_WIDTH: Pixels = px(1.0);
    /// `FocusVisualMargin` of a button, outwards.
    pub const BUTTON_MARGIN: Pixels = px(3.0);
    /// Horizontal `FocusVisualMargin` of a slider, outwards.
    pub const SLIDER_MARGIN: Pixels = px(7.0);
    pub const OUTER: Themed = Themed {
        light: argb(0xE400_0000),
        dark: argb(0xFFFF_FFFF),
    };
    pub const INNER: Themed = Themed {
        light: argb(0xB3FF_FFFF),
        dark: argb(0xB300_0000),
    };
}

/// The default horizontal `Slider`.
pub mod slider {
    use super::{Pixels, Themed, argb, px};

    pub const HEIGHT: Pixels = px(32.0);
    pub const TRACK_HEIGHT: Pixels = px(4.0);
    /// The thumb's layout width, which bounds its travel.
    pub const THUMB_SIZE: f32 = 18.0;
    /// The thumb's border draws this far outside its layout box.
    pub const THUMB_OVERHANG: f32 = 2.0;
    /// Inner dot at rest, under the pointer and pressed.
    pub const DOT: Pixels = px(10.32);
    pub const DOT_HOVER: Pixels = px(14.0);
    pub const DOT_PRESSED: Pixels = px(8.52);
    /// `SliderTopHeaderMargin`.
    pub const HEADER_GAP: Pixels = px(4.0);
    /// `ControlStrongFillColorDefault`.
    pub const TRACK: Themed = Themed {
        light: argb(0x7200_0000),
        dark: argb(0x8BFF_FFFF),
    };
    /// `ControlSolidFillColorDefault`.
    pub const THUMB: Themed = Themed {
        light: argb(0xFFFF_FFFF),
        dark: argb(0xFF45_4545),
    };
}

/// The default vertical `ColorPicker` without alpha.
pub mod color_picker {
    use super::{Pixels, Themed, argb, px};

    /// Side of the spectrum square.
    pub const SPECTRUM: f32 = 256.0;
    pub const PREVIEW_GAP: Pixels = px(12.0);
    pub const PREVIEW_WIDTH: Pixels = px(44.0);
    /// `ColorPickerVerticalOrientationMinWidth`.
    pub const WIDTH: f32 = 312.0;
    /// Space above and below the picker's content.
    pub const PADDING_BLOCK: f32 = 4.0;
    pub const SPECTRUM_BOTTOM: f32 = 16.0;
    pub const SLIDER_BOTTOM: f32 = 6.0;
    /// Space above each channel field.
    pub const FIELD_GAP: f32 = 12.0;
    pub const ENTRIES_BOTTOM: f32 = 12.0;
    pub const FIELD_HEIGHT: f32 = 32.0;
    pub const FIELD_WIDTH: Pixels = px(120.0);
    pub const HEX_WIDTH: Pixels = px(132.0);
    pub const LABEL_GAP: Pixels = px(8.0);
    /// Track of the third-dimension slider.
    pub const TRACK_HEIGHT: Pixels = px(12.0);
    pub const TRACK_RADIUS: Pixels = px(6.0);
    pub const SLIDER_DOT: Pixels = px(10.0);
    /// The selection ellipse, its line, and the focus ellipse around it.
    pub const SELECTION: f32 = 16.0;
    pub const SELECTION_STROKE: Pixels = px(2.0);
    pub const SELECTION_HOVER_OPACITY: f32 = 0.8;
    /// `TextFillColorPrimary`, the slider's dot.
    pub const DOT_FILL: Themed = Themed {
        light: argb(0xE400_0000),
        dark: argb(0xFFFF_FFFF),
    };

    /// Natural height of the whole picker.
    pub const HEIGHT: f32 = 2.0 * PADDING_BLOCK
        + SPECTRUM
        + SPECTRUM_BOTTOM
        + 32.0
        + SLIDER_BOTTOM
        + FIELD_HEIGHT
        + 3.0 * (FIELD_GAP + FIELD_HEIGHT)
        + ENTRIES_BOTTOM;
}

/// The default `FlyoutPresenter`.
pub mod flyout {
    use super::{Pixels, px};

    /// `FlyoutContentPadding`.
    pub const PADDING_X: Pixels = px(16.0);
    pub const PADDING_TOP: Pixels = px(15.0);
    pub const PADDING_BOTTOM: Pixels = px(17.0);
    pub const BORDER: f32 = 1.0;
    pub const MIN_WIDTH: f32 = 96.0;
    pub const MAX_WIDTH: f32 = 456.0;
    pub const MIN_HEIGHT: f32 = 40.0;
    pub const MAX_HEIGHT: f32 = 758.0;
    /// Distance between a flyout and its target.
    pub const TARGET_GAP: Pixels = px(4.0);
}
