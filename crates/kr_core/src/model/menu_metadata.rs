use crate::core::{
    color::Color,
    flags::{Flag, Flags},
    ids::ImageId,
};

/// Host component properties retained through presentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum MenuMetadataFlag {
    Visible = 1 << 0,
    Dynamic = 1 << 1,
    MayHaveMnemonics = 1 << 2,
    MinorTextIsUrl = 1 << 3,
    MinorIconOnRight = 1 << 4,
    ForceAccelerator = 1 << 5,
    Alerted = 1 << 6,
    NewFeature = 1 << 7,
    ButtonGroupMember = 1 << 8,
    ActionableSubmenu = 1 << 9,
    CustomFont = 1 << 10,
}

impl Flag for MenuMetadataFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// The raw accelerator is browser metadata, interpreted at the app boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MenuKeyboardAccelerator {
    pub key_code: u32,
    pub modifiers: i32,
    pub key_state: u32,
    pub time_ticks_us: i64,
    pub source_device_id: i32,
    pub interrupted_by_mouse_event: bool,
}

/// Font rendering parameters reported by the browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum MenuFontFlag {
    Antialiasing = 1 << 0,
    SubpixelPositioning = 1 << 1,
    Autohinter = 1 << 2,
    UseBitmaps = 1 << 3,
}

impl Flag for MenuFontFlag {
    fn bits(self) -> u32 {
        self as u32
    }
}

/// Optional host typography for a menu item.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuFont {
    pub family: String,
    pub actual_families: Vec<String>,
    pub size_pixels: i32,
    pub style: i32,
    pub weight: i32,
    pub height: i32,
    pub baseline: i32,
    pub cap_height: i32,
    pub render_flags: Flags<MenuFontFlag>,
    pub hinting: u32,
    pub subpixel_rendering: u32,
    pub text_contrast: f32,
    pub text_gamma: f32,
}

/// An optional resolved colour for a browser-owned semantic role.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MenuColor {
    pub role: u32,
    pub semantic_id: i32,
    pub color: Option<Color>,
}

/// Browser component data survives even when the native view omits it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuItemMetadata {
    pub source_type: i32,
    pub source_command_id: i32,
    pub source_index: u64,
    pub source_button_type: Option<i32>,
    pub source_button_index: u64,
    pub flags: Flags<MenuMetadataFlag>,
    pub radio_group: i32,
    pub separator_type: i32,
    pub badge_type: u32,
    pub secondary_label: String,
    pub minor_text: String,
    pub accessible_name: String,
    pub element_identifier: String,
    pub button_row_label: String,
    pub minor_icon: Option<ImageId>,
    pub keyboard_accelerator: Option<MenuKeyboardAccelerator>,
    pub fonts: Vec<MenuFont>,
    pub colors: Vec<MenuColor>,
    pub font_style: i32,
    pub font_size_pixels: i32,
    pub font_weight: i32,
    pub font_height: i32,
    pub font_baseline: i32,
    pub font_cap_height: i32,
}
