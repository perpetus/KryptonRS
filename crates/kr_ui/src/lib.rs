//! KryptonRS's design system: the theme, area design tokens, embedded icons &
//! artwork, off-thread verified bundled fonts, and reusable elements.
//!
//! It knows nothing about tabs, the browser or app state, and depends on no
//! platform crates. Elements that need app state live in `kr_shell`, and
//! OS-specific listeners push updates into [`Theme`] from edge crates.

pub mod assets;
mod check_box;
pub mod clipboard;
pub mod color;
mod color_picker;
pub mod combo_box;
pub mod composition_layer;
pub mod compositor_backdrop;
pub mod compositor_edge_shimmer;
pub mod compositor_progress;
pub mod compositor_shine;
pub mod compositor_sprite;
pub mod container_marker;
mod control_paint;
pub mod fade_text;
mod focus_ring;
pub mod focus_stop;
pub mod folder_icon;
pub mod fonts;
mod glass;
mod glass_thumb;
mod glide;
mod hover_fill;
pub mod icon;
mod icon_button;
pub mod last_frame;
pub mod layout_preview;
pub mod layout_rounding;
pub mod look;
mod look_font;
mod look_preview;
pub mod menu_row;
mod native_slider;
pub mod nav_pane;
pub mod number_box;
mod palette;
pub mod popup_card;
pub mod popup_entrance;
pub mod popup_shadow;
mod progress_ring;
pub mod radio_card;
pub mod settings_card;
pub mod slider;
pub mod spell_check;
pub mod spring;
pub mod sprite_icon;
mod symbol_font;
pub mod text_input;
pub mod text_menu;
pub mod text_trim;
mod theme;
mod theme_scope;
pub mod toggle_switch;
pub mod tokens;
mod typography;
pub mod voice_glow;
mod wheel_glide;

pub use assets::{IconPack, IconRole, KrAssets, OnboardingArtwork, OnboardingMedia};
pub use check_box::CheckBox;
pub use color_picker::ColorPicker;
pub use combo_box::{ComboBox, ComboBoxItem};
pub use container_marker::{ContainerMarker, ContainerMarkerOrientation};
pub use control_paint::{ControlPaint, HighlightPaint, PaintedControl};
pub use fade_text::{FadeText, FadeTextCache};
pub use focus_ring::{FocusRing, keyboard_focused};
pub use focus_stop::FocusStop;
pub use folder_icon::{FolderIcon, LiveFolderProviderKind};
pub use fonts::{BundledFontLoader, BundledFontState};
pub use glass::Glass;
pub use glass_thumb::GlassSlider;
pub use glide::Glide;
pub use hover_fill::{HoverFill, HoverLink};
pub use icon::{Icon, IconAccents, IconArtwork, IconSurface, IconView};
pub use icon_button::IconButton;
pub use layout_preview::{
    LayoutPreview, LayoutPreviewPalette, LayoutPreviewSpec, PreviewBlock, PreviewFill, PreviewRect,
};
pub use look::{Look, LookSizes, LookStyle};
pub use look_font::InstalledFonts;
pub use look_preview::LookPreview;
pub use menu_row::{MenuRow, MenuRowKind, MenuSectionHeader, MenuSeparator};
pub use native_slider::NativeSlider;
pub use nav_pane::{NavPaneItem, NavPaneMode, SettingsNavPane};
pub use number_box::NumberBox;
pub use palette::{ChromeInk, Palette, SystemColors};
pub use popup_shadow::{
    PopupShadowCache, PopupShadowDepth, PopupShadowInsets, PopupShadowNineGrid, PopupShadowSpec,
};
pub use progress_ring::ProgressRing;
pub use radio_card::{RadioCard, SegmentedChoice};
pub use settings_card::{SettingsCard, SettingsExpander, SettingsRow, SettingsSectionView};
pub use slider::Slider;
pub use spell_check::{
    SPELL_SQUIGGLE_COLOR, SPELL_SUGGESTION_MAX_COUNT, SpellChecker, SpellError, SpellErrorKind,
    init_spell_checker, spell_checker,
};
pub use sprite_icon::{Sprite, SpriteIcon, SpriteStripCache};
pub use symbol_font::offers_symbol;
pub use text_input::{
    TextInput, TextInputContextItem, TextInputContextMenu, TextInputPolicy, TextInputScope,
    TextInputVariant, prose_line_count, prose_line_height, search_font, search_font_size,
};
pub use text_trim::{EllipsisCache, truncate_character_ellipsis};
pub use theme::{
    ActiveTheme, Appearance, AppearanceSettings, CornerStyle, RowHeight, Theme, ThemeInputs, init,
    update_appearance, update_system_colors,
};
pub use theme_scope::{remove_window_theme, set_window_theme, theme_for_window};
pub use toggle_switch::ToggleSwitch;
pub use tokens::chrome::{Radii, Spacing};
pub use tokens::menus::MenuDensity;
pub use tokens::motion::{CubicBezier, MotionSpeed, MotionTokens, ReduceMotion};
pub use typography::{BUNDLED_FONTS, BundledFontSpec, Typography};
