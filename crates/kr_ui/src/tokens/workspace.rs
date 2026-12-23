//! Workspace footer, space creation, icon picker, containers, theme presets,
//! theme editor, and Boost editor tokens from `design/tokens.json` and area
//! token files (`containers.json`, `space-creation.json`, `workspace-picker.json`).

use gpui::{Pixels, Rgba, px};

use crate::color::{argb, rgb};

/// Workspace dialog geometry from the platform ContentDialog template.
pub mod dialog {
    use gpui::{Pixels, px};

    /// `ContentDialogMinWidth`.
    pub const MIN_WIDTH: Pixels = px(320.0);
    /// `ContentDialogMaxWidth`.
    pub const MAX_WIDTH: Pixels = px(548.0);
}

/// Swipe-to-create edge badge geometry.
pub mod swipe_add {
    use gpui::{Pixels, px};

    /// Width of the sliding badge container.
    pub const CONTAINER: f32 = 100.0;
    /// Radial glow width.
    pub const GRADIENT: Pixels = px(200.0);
    /// Badge diameter.
    pub const BADGE: Pixels = px(30.0);
    /// Inset from the edge.
    pub const INSET: Pixels = px(10.0);
    /// Badge progress stroke.
    pub const STROKE: Pixels = px(2.4);
    /// Full circle after the commit threshold is reached.
    pub const READY_STROKE: Pixels = px(15.0);
    /// Fraction of the badge occupied by its glyph.
    pub const ICON_FRACTION: f32 = 0.55;
    /// White tint mixed into the edge badge.
    pub const MIX_WHITE: u32 = 0xFF_FF_FF;
}

/// Default workspace theme accent and opacity range (`theme`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeTokens {
    pub default_accent: Rgba,
    pub opacity: f32,
    pub min_opacity: f32,
    pub max_opacity: f32,
    pub preset_swatch_size: Pixels,
}

/// Default `theme` tokens.
pub const THEME: ThemeTokens = ThemeTokens {
    default_accent: argb(0xFF5D_566A),
    opacity: 0.4,
    min_opacity: 0.25,
    max_opacity: 0.8,
    preset_swatch_size: px(26.0),
};

/// One named workspace theme colour swatch (`themePresets`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemePreset {
    pub name: &'static str,
    pub color: Rgba,
}

/// Sixteen workspace theme presets (`themePresets`).
pub const THEME_PRESETS: [ThemePreset; 16] = [
    ThemePreset {
        name: "Paper",
        color: argb(0xFFF4_EFDF),
    },
    ThemePreset {
        name: "Rose",
        color: argb(0xFFF0_B8CD),
    },
    ThemePreset {
        name: "Lilac",
        color: argb(0xFFE9_C3E3),
    },
    ThemePreset {
        name: "Coral",
        color: argb(0xFFDA_7682),
    },
    ThemePreset {
        name: "Peach",
        color: argb(0xFFEB_8570),
    },
    ThemePreset {
        name: "Sand",
        color: argb(0xFFDC_CE7F),
    },
    ThemePreset {
        name: "Mint",
        color: argb(0xFF5B_ECAD),
    },
    ThemePreset {
        name: "Slate",
        color: argb(0xFF91_9BB5),
    },
    ThemePreset {
        name: "Plum",
        color: argb(0xFF5D_566A),
    },
    ThemePreset {
        name: "Orchid",
        color: argb(0xFF99_7096),
    },
    ThemePreset {
        name: "Clay",
        color: argb(0xFF95_6066),
    },
    ThemePreset {
        name: "Terracotta",
        color: argb(0xFF9C_6645),
    },
    ThemePreset {
        name: "Sage",
        color: argb(0xFF51_7B6C),
    },
    ThemePreset {
        name: "Ocean",
        color: argb(0xFF57_6E75),
    },
    ThemePreset {
        name: "Umber",
        color: argb(0xFF83_6D5F),
    },
    ThemePreset {
        name: "Forest",
        color: argb(0xFF44_7464),
    },
];

/// Six default Space badge colours (`spaceColors`).
pub const SPACE_COLORS: [Rgba; 6] = [
    argb(0xFF7C_5CFF),
    argb(0xFF3B_82F6),
    argb(0xFF10_B981),
    argb(0xFFF5_9E0B),
    argb(0xFFEF_4444),
    argb(0xFFEC_4899),
];

/// Sidebar workspace footer strip tokens (`workspaceFooter`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorkspaceFooterTokens {
    pub button_size: Pixels,
    pub gap: Pixels,
    pub icon_size: Pixels,
    pub inactive_opacity: f32,
    /// Opacity of the other icons while one is being moved.
    pub reorder_opacity: f32,
}

/// Default `workspaceFooter` tokens.
pub const WORKSPACE_FOOTER: WorkspaceFooterTokens = WorkspaceFooterTokens {
    button_size: px(30.0),
    gap: px(3.0),
    icon_size: px(12.0),
    inactive_opacity: 0.4,
    reorder_opacity: 0.2,
};

/// Inline Space creation drawer tokens (`design/tokens/space-creation.json`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpaceCreationTokens {
    pub section_gap: Pixels,
    pub row_gap: Pixels,
    pub padding_inline: Pixels,
    pub padding_block: Pixels,
    pub heading_gap: Pixels,
    pub heading_size: Pixels,
    pub description_opacity: f32,
    pub field_gap: Pixels,
    pub field_padding_inline: Pixels,
    pub field_padding_leading: Pixels,
    pub field_padding_block: Pixels,
    pub field_radius: Pixels,
    pub choice_padding: Pixels,
    pub choice_button_radius: Pixels,
    pub icon_button_size: Pixels,
    pub icon_size: Pixels,
    pub icon_outline_width: Pixels,
    pub icon_outline_pad: Pixels,
    pub row_min_height: Pixels,
    pub theme_padding: Pixels,
    pub footer_gap: Pixels,
    pub address_opacity: f32,
    pub address_fade_ms: f32,
    pub offset: Pixels,
    pub stagger_ms: f32,
    pub exit_ms: f32,
    pub exit_blur: Pixels,
    pub icon_button_height: Pixels,
    pub field_alpha: u8,
    pub secondary_alpha: u8,
    pub outline_alpha: u8,
    pub dark_ink: Rgba,
    pub light_ink: Rgba,
}

/// Default `spaceCreation` tokens.
pub const SPACE_CREATION: SpaceCreationTokens = SpaceCreationTokens {
    section_gap: px(51.2),
    row_gap: px(9.6),
    padding_inline: px(5.0),
    padding_block: px(3.0),
    heading_gap: px(5.0),
    heading_size: px(18.0),
    description_opacity: 0.4,
    field_gap: px(8.0),
    field_padding_inline: px(6.0),
    field_padding_leading: px(8.0),
    field_padding_block: px(9.0),
    field_radius: px(8.0),
    choice_padding: px(4.0),
    choice_button_radius: px(6.0),
    icon_button_size: px(24.0),
    icon_size: px(16.0),
    icon_outline_width: px(1.0),
    icon_outline_pad: px(2.0),
    row_min_height: px(24.0),
    theme_padding: px(10.0),
    footer_gap: px(8.0),
    address_opacity: 0.0,
    address_fade_ms: 250.0,
    offset: px(20.0),
    stagger_ms: 30.0,
    exit_ms: 300.0,
    exit_blur: px(2.0),
    icon_button_height: px(20.0),
    field_alpha: 13,
    secondary_alpha: 26,
    outline_alpha: 128,
    dark_ink: rgb(0xFFFFFF),
    light_ink: rgb(0x000000),
};

/// Workspace icon/emoji picker grid tokens (`workspacePicker`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorkspacePickerTokens {
    pub width: Pixels,
    pub columns: usize,
    pub cell_size: Pixels,
    pub gap: Pixels,
    pub max_height: Pixels,
    pub icon_size: Pixels,
    pub chevron_size: Pixels,
    pub preview_width: Pixels,
    pub preview_height: Pixels,
    pub emoji_family: &'static str,
}

/// Default `workspacePicker` tokens.
pub const WORKSPACE_PICKER: WorkspacePickerTokens = WorkspacePickerTokens {
    width: px(312.0),
    columns: 7,
    cell_size: px(36.0),
    gap: px(6.0),
    max_height: px(240.0),
    icon_size: px(22.0),
    chevron_size: px(12.0),
    preview_width: px(76.0),
    preview_height: px(40.0),
    emoji_family: "Segoe UI Emoji",
};

/// Workspace icon picker tab strip tokens (`design/tokens/workspace-picker.json`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorkspacePickerTabsTokens {
    pub width: Pixels,
    pub header_inline: Pixels,
    pub header_block: Pixels,
    pub tab_gap: Pixels,
    pub tab_padding: Pixels,
    pub tab_radius: Pixels,
    pub tab_text_size: Pixels,
    pub tab_min_height: Pixels,
    pub side_slot: Pixels,
    pub page_slide_ms: f32,
    pub contrast_fill_opacity: f32,
}

/// Default `workspacePickerTabs` tokens.
pub const WORKSPACE_PICKER_TABS: WorkspacePickerTabsTokens = WorkspacePickerTabsTokens {
    width: px(250.0),
    header_inline: px(16.0),
    header_block: px(6.0),
    tab_gap: px(4.0),
    tab_padding: px(6.0),
    tab_radius: px(4.0),
    tab_text_size: px(12.0),
    tab_min_height: px(24.0),
    side_slot: px(24.0),
    page_slide_ms: 150.0,
    contrast_fill_opacity: 0.1,
};

/// Container markers and 8-colour swatch palette (`design/tokens/containers.json`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContainerTokens {
    pub marker_edge_width: Pixels,
    pub marker_top_height: Pixels,
    pub marker_top_inset_ratio: f32,
    pub marker_top_radius: Pixels,
    pub row_gap: Pixels,
    pub swatch_size: Pixels,
    pub swatch_radius: Pixels,
    pub glyph_size: Pixels,
    pub dark_swatch_ink: Rgba,
    pub light_swatch_ink: Rgba,
    pub palette: [Rgba; 8],
}

/// Default `containers` tokens.
pub const CONTAINERS: ContainerTokens = ContainerTokens {
    marker_edge_width: px(3.0),
    marker_top_height: px(2.0),
    marker_top_inset_ratio: 0.5,
    marker_top_radius: px(1.0),
    row_gap: px(8.0),
    swatch_size: px(30.0),
    swatch_radius: px(6.0),
    glyph_size: px(16.0),
    dark_swatch_ink: rgb(0x000000),
    light_swatch_ink: rgb(0xFFFFFF),
    palette: [
        rgb(0x37ADFF),
        rgb(0x00C79A),
        rgb(0x51CD00),
        rgb(0xFFCB00),
        rgb(0xFF9F00),
        rgb(0xFF613D),
        rgb(0xFF4BDA),
        rgb(0xAF51F5),
    ],
};

/// Workspace theme editor colours (`editorLight` / `editorDark`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EditorPalette {
    pub controls_card_top: Rgba,
    pub controls_card_bottom: Rgba,
    pub controls_card_border: Rgba,
    pub opacity_track: Rgba,
    pub board: Rgba,
    pub dots: Rgba,
    pub foreground: Rgba,
    pub hover: Rgba,
    pub selection: Rgba,
    pub dial_dots: Rgba,
    pub dial_handler: Rgba,
    pub wave: Rgba,
    pub wave_muted: Rgba,
    pub thumb: Rgba,
    pub point_border: Rgba,
}

impl EditorPalette {
    /// Light-mode theme editor palette.
    pub const LIGHT: Self = Self {
        controls_card_top: argb(0xB3FF_FFFF),
        controls_card_bottom: argb(0x33FF_FFFF),
        controls_card_border: argb(0x1400_0000),
        opacity_track: argb(0x1A00_0000),
        board: argb(0x0D00_0000),
        dots: argb(0x1A00_0000),
        foreground: argb(0xB300_0000),
        hover: argb(0x1A00_0000),
        selection: argb(0x1A00_0000),
        dial_dots: argb(0x4D00_0000),
        dial_handler: argb(0xFF75_7575),
        wave: argb(0xFF5A_5A5A),
        wave_muted: argb(0x804D_4D4D),
        thumb: argb(0xFF00_0000),
        point_border: argb(0xFFFF_FFFF),
    };

    /// Dark-mode theme editor palette.
    pub const DARK: Self = Self {
        controls_card_top: argb(0x14FF_FFFF),
        controls_card_bottom: argb(0x04FF_FFFF),
        controls_card_border: argb(0x1AFF_FFFF),
        opacity_track: argb(0x1AFF_FFFF),
        board: argb(0x08FF_FFFF),
        dots: argb(0x0DFF_FFFF),
        foreground: argb(0xE6FF_FFFF),
        hover: argb(0x1AFF_FFFF),
        selection: argb(0x1AFF_FFFF),
        dial_dots: argb(0x4DFF_FFFF),
        dial_handler: argb(0xFFD1_D1D1),
        wave: argb(0xFFA1_A1A1),
        wave_muted: argb(0x80A1_A1A1),
        thumb: argb(0xFFFF_FFFF),
        point_border: argb(0xFFFF_FFFF),
    };
}

/// Workspace theme editor geometry (`themeEditor`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeEditorTokens {
    pub width: Pixels,
    pub padding: Pixels,
    pub border_width: Pixels,
    pub radius: Pixels,
    pub board_radius_inset: Pixels,
    pub controls_card_radius: Pixels,
    pub controls_card_border_width: Pixels,
    pub controls_card_padding_inline: Pixels,
    pub controls_card_padding_top: Pixels,
    pub controls_card_padding_bottom: Pixels,
    pub board_dot_pitch: f32,
    pub board_dot_radius: f32,
    pub board_dot_phase: f32,
    pub scheme_top: Pixels,
    pub action_bottom: Pixels,
    pub button_size: Pixels,
    pub button_gap: Pixels,
    pub icon_size: Pixels,
    pub primary_size: Pixels,
    pub primary_border: Pixels,
    pub secondary_size: Pixels,
    pub secondary_border: Pixels,
    pub swatch_size: Pixels,
    pub page_button_size: Pixels,
    pub page_button_disabled_opacity: f32,
    pub row_gap: Pixels,
    pub control_gap_rem: f32,
    pub dial_size_rem: f32,
    pub dial_inner_fraction: f32,
    pub dial_dots: usize,
    pub dial_dot_size: Pixels,
    pub dial_inactive_opacity: f32,
    pub dial_handler_width: Pixels,
    pub dial_handler_height: Pixels,
    pub dial_handler_radius: Pixels,
    pub thumb_height: Pixels,
    pub thumb_width: Pixels,
    pub thumb_growth: Pixels,
    pub opacity_track_height: Pixels,
    pub opacity_track_inset_start: Pixels,
    pub opacity_track_inset_end: Pixels,
    pub opacity_step: f32,
    pub wave_width: f32,
    pub wave_height: f32,
    pub wave_origin_y: f32,
    pub wave_reference_y: f32,
    pub wave_stroke: f32,
    pub color_reference_size: f32,
    pub color_padding: f32,
    pub color_offset: f32,
    pub color_distance_bias: f32,
    pub keyboard_step: f32,
    pub mesh_subdivisions: usize,
}

/// Default `themeEditor` tokens.
pub const THEME_EDITOR: ThemeEditorTokens = ThemeEditorTokens {
    width: px(380.0),
    padding: px(10.0),
    border_width: px(1.0),
    radius: px(8.0),
    board_radius_inset: px(4.0),
    controls_card_radius: px(22.0),
    controls_card_border_width: px(1.0),
    controls_card_padding_inline: px(0.0),
    controls_card_padding_top: px(14.0),
    controls_card_padding_bottom: px(4.0),
    board_dot_pitch: 6.0,
    board_dot_radius: 1.0,
    board_dot_phase: 1.0,
    scheme_top: px(15.0),
    action_bottom: px(8.0),
    button_size: px(30.0),
    button_gap: px(5.0),
    icon_size: px(18.0),
    primary_size: px(38.0),
    primary_border: px(6.0),
    secondary_size: px(16.0),
    secondary_border: px(3.0),
    swatch_size: px(26.0),
    page_button_size: px(28.0),
    page_button_disabled_opacity: 0.4,
    row_gap: px(10.0),
    control_gap_rem: 1.5,
    dial_size_rem: 5.0,
    dial_inner_fraction: 0.6,
    dial_dots: 16,
    dial_dot_size: px(4.0),
    dial_inactive_opacity: 0.4,
    dial_handler_width: px(6.0),
    dial_handler_height: px(8.0),
    dial_handler_radius: px(2.0),
    thumb_height: px(40.0),
    thumb_width: px(10.0),
    thumb_growth: px(15.0),
    opacity_track_height: px(16.0),
    opacity_track_inset_start: px(3.0),
    opacity_track_inset_end: px(5.0),
    opacity_step: 0.001,
    wave_width: 455.0,
    wave_height: 70.0,
    wave_origin_y: -7.605,
    wave_reference_y: 27.3,
    wave_stroke: 8.0,
    color_reference_size: 358.0,
    color_padding: 30.0,
    color_offset: 29.0,
    color_distance_bias: 0.2,
    keyboard_step: 0.01,
    mesh_subdivisions: 16,
};

/// Boost editor palette (`boostEditor.light` / `.dark`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoostPalette {
    pub background: Rgba,
    pub header: Rgba,
    pub tile: Rgba,
    pub text: Rgba,
    pub muted: Rgba,
    pub dots: Rgba,
    pub frame_start: Rgba,
    pub frame_end: Rgba,
    pub accent: Rgba,
    pub accent_text: Rgba,
    pub default_background: Rgba,
    pub default_foreground: Rgba,
}

impl BoostPalette {
    /// Light-mode Boost editor palette.
    pub const LIGHT: Self = Self {
        background: argb(0xFFF7_F7F6),
        header: argb(0xFFE7_E7E6),
        tile: argb(0xFFE5_E5E4),
        text: argb(0xFF19_1919),
        muted: argb(0xFF55_5555),
        dots: argb(0xFFD0_D0D0),
        frame_start: argb(0xFFC3_C3C3),
        frame_end: argb(0xFF55_5555),
        accent: argb(0xFF51_47BA),
        accent_text: argb(0xFFFF_FFFF),
        default_background: argb(0xFFBD_BDBD),
        default_foreground: argb(0xFF45_4545),
    };

    /// Dark-mode Boost editor palette.
    pub const DARK: Self = Self {
        background: argb(0xFF17_1716),
        header: argb(0xFF27_2726),
        tile: argb(0xFF26_2625),
        text: argb(0xFFF4_F4F4),
        muted: argb(0xFFBF_BFBF),
        dots: argb(0xFF39_3939),
        frame_start: argb(0xFF41_4141),
        frame_end: argb(0xFFBD_BDBD),
        accent: argb(0xFF51_47BA),
        accent_text: argb(0xFFFF_FFFF),
        default_background: argb(0xFFBD_BDBD),
        default_foreground: argb(0xFF45_4545),
    };
}

/// Boost editor panel geometry (`boostEditor`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoostEditorTokens {
    pub width: Pixels,
    pub padding: Pixels,
    pub body_padding_top: Pixels,
    pub font_panel_padding: Pixels,
    pub gap: Pixels,
    pub header_height: Pixels,
    pub header_button_size: Pixels,
    pub footer_height: Pixels,
    pub palette_size: Pixels,
    pub palette_padding: Pixels,
    pub palette_radius: Pixels,
    pub dot_pitch: Pixels,
    pub dot_size: Pixels,
    pub orbit_size: Pixels,
    pub foreground_knob: Pixels,
    pub background_knob: Pixels,
    pub knob_border: Pixels,
    pub button_height: Pixels,
    pub radius: Pixels,
    pub font_size: Pixels,
    pub icon_size: Pixels,
    pub label_size: Pixels,
    pub header_size: Pixels,
    pub font_columns: usize,
    pub font_cell_height: Pixels,
    pub code_width: Pixels,
    pub code_height: Pixels,
    pub min_height: Pixels,
    pub height: Pixels,
    pub drag_threshold: Pixels,
    pub color_hit_slop: Pixels,
    pub color_controls_width: Pixels,
    pub border_width: Pixels,
}

/// Default `boostEditor` tokens.
pub const BOOST_EDITOR: BoostEditorTokens = BoostEditorTokens {
    width: px(184.0),
    padding: px(16.0),
    body_padding_top: px(6.0),
    font_panel_padding: px(2.0),
    gap: px(14.0),
    header_height: px(40.0),
    header_button_size: px(24.0),
    footer_height: px(70.0),
    palette_size: px(150.0),
    palette_padding: px(8.0),
    palette_radius: px(8.0),
    dot_pitch: px(6.0),
    dot_size: px(2.0),
    orbit_size: px(100.0),
    foreground_knob: px(24.0),
    background_knob: px(32.0),
    knob_border: px(3.0),
    button_height: px(38.0),
    radius: px(6.0),
    font_size: px(13.333_333),
    icon_size: px(14.0),
    label_size: px(12.0),
    header_size: px(12.0),
    font_columns: 5,
    font_cell_height: px(26.0),
    code_width: px(420.0),
    code_height: px(300.0),
    min_height: px(420.0),
    height: px(770.0),
    drag_threshold: px(4.0),
    color_hit_slop: px(3.0),
    color_controls_width: px(200.0),
    border_width: px(1.0),
};

/// Boost toolbar indicator tokens (`boostTools`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoostToolsTokens {
    pub animation_ms: f32,
    pub indicator_size: Pixels,
}

/// Default `boostTools` tokens.
pub const BOOST_TOOLS: BoostToolsTokens = BoostToolsTokens {
    animation_ms: 3000.0,
    indicator_size: px(24.0),
};
