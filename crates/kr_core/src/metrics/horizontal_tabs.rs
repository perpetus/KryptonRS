//! Horizontal tab geometry in DIPs, with dimensionless address reductions.

pub const TAB_STANDARD_WIDTH: f32 = 232.0;
pub const TAB_PINNED_WIDTH: f32 = 40.0;
pub const TAB_MINIMUM_ACTIVE_WIDTH: f32 = 32.0;
pub const TAB_MINIMUM_INACTIVE_WIDTH: f32 = 16.0;
pub const TAB_CONTENT_INSET: f32 = 8.0;
pub const TAB_CLOSE_MINIMUM_CONTENT_WIDTH: f32 = 68.0;
/// Extra width above `TAB_PINNED_WIDTH` at which an animating pinned tab
/// renders as a normal tab (`kPinnedTabExtraWidthToRenderAsNormal`, `tab.cc:116`).
pub const PINNED_EXTRA_WIDTH_TO_RENDER_AS_NORMAL: f32 = 30.0;
/// Extra spacing between alert indicator and close button when both fit
/// (`kTabAlertIndicatorCloseButtonPaddingAdjustment`, `tab.cc:121`).
pub const ALERT_CLOSE_PADDING_ADJUSTMENT: f32 = 4.0;
/// Trailing slop added to the horizontal strip mouse-watcher bounds
/// (`kMouseWatcherHorizontalSlop`, `horizontal_tab_closing_helper.cc:33`).
pub const CLOSING_WATCHER_HORIZONTAL_SLOP: f32 = 60.0;
/// Bottom slop added to the horizontal strip mouse-watcher bounds
/// (`kMouseWatcherVerticalSlop`, `horizontal_tab_closing_helper.cc:31`).
pub const CLOSING_WATCHER_VERTICAL_SLOP: f32 = 40.0;
pub const GROUP_GAP: f32 = 6.0;
pub const GROUP_PADDING: f32 = 2.0;
pub const GROUP_RADIUS: f32 = 10.0;
pub const ACTIVE_FLARE: f32 = 8.0;
pub const FOLDER_CHIP_MAX_WIDTH: f32 = 180.0;
pub const FOLDER_CHEVRON_SIZE: f32 = 10.0;
pub const CHEVRON_GAP: f32 = 6.0;
pub const COMPACT_ADDRESS_WIDTH: f32 = 350.0;
pub const CENTERED_MAX_WIDTH: f32 = 700.0;

/// Toolbar width thresholds and the fraction each removes from the address field.
pub const CENTERED_STEPS: [(f32, f32); 3] = [(1000.0, 0.12), (800.0, 0.10), (600.0, 0.05)];
