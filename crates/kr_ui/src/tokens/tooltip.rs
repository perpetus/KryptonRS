//! Tooltip geometry, colours, and timing from XAML's default `ToolTip`
//! (`ToolTip_themeresources.xaml`, `ToolTipService_Partial.h`,
//! `ToolTip_Partial.h`), which KryptonUI's chrome uses unstyled.

use gpui::{Pixels, Rgba, px};

use crate::color::argb;

/// Tooltip card metrics and pointer timing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TooltipTokens {
    /// `ToolTipContentThemeFontSize`.
    pub font_size: Pixels,
    /// `ToolTipBorderPadding` (9,6,9,8).
    pub padding_left: Pixels,
    pub padding_top: Pixels,
    pub padding_right: Pixels,
    pub padding_bottom: Pixels,
    /// `ToolTipBorderThemeThickness`.
    pub border_width: Pixels,
    /// `ControlCornerRadius`.
    pub radius: Pixels,
    /// `ToolTipMaxWidth`.
    pub max_width: Pixels,
    /// `DEFAULT_MOUSE_OFFSET`: gap between the pointer and the card.
    pub mouse_offset: Pixels,
    /// `DEFAULT_SPI_GETMOUSEHOVERTIME`; a pointer opens after twice this.
    pub hover_time_ms: u64,
    /// `BETWEEN_SHOW_DELAY_MS`: a tooltip opened this soon after another
    /// closed waits one hover time instead of two.
    pub between_show_delay_ms: u64,
    /// `DEFAULT_SHOW_DURATION_SECONDS`.
    pub show_duration_ms: u64,
    /// How long a tooltip fades in, unless another one was just open.
    pub fade_ms: f32,
}

/// XAML's default tooltip metrics.
pub const TOOLTIP: TooltipTokens = TooltipTokens {
    font_size: px(12.0),
    padding_left: px(9.0),
    padding_top: px(6.0),
    padding_right: px(9.0),
    padding_bottom: px(8.0),
    border_width: px(1.0),
    radius: px(4.0),
    max_width: px(320.0),
    mouse_offset: px(20.0),
    hover_time_ms: 400,
    between_show_delay_ms: 200,
    show_duration_ms: 5000,
    fade_ms: 125.0,
};

/// Tooltip colours (`ToolTipBackgroundBrush` fallback, `ToolTipBorderBrush`,
/// `ToolTipForegroundBrush`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TooltipPalette {
    pub background: Rgba,
    pub border: Rgba,
    pub text: Rgba,
}

impl TooltipPalette {
    /// Light theme: `AcrylicInAppFillColorDefault` fallback, `SurfaceStrokeColorFlyout`,
    /// `TextFillColorPrimary`.
    pub const LIGHT: Self = Self {
        background: argb(0xFFF9_F9F9),
        border: argb(0x0F00_0000),
        text: argb(0xE400_0000),
    };

    /// Dark theme.
    pub const DARK: Self = Self {
        background: argb(0xFF2C_2C2C),
        border: argb(0x3300_0000),
        text: argb(0xFFFF_FFFF),
    };
}
