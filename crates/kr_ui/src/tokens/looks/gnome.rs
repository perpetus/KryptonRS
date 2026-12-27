//! GNOME's application style: soft fills of the text colour, large radii and
//! no outlines.

use gpui::{Rgba, px};

use super::{CLEAR, menu_row};
use crate::{
    color::{argb, rgb, wash},
    look::{
        CaptionShape, CaptionSizes, ControlFill, Corners, FocusStyle, LookColors, LookSizes,
        LookStyle, MenuHighlight, SegmentSizes, SliderSizes, SwitchSizes, TextSizes,
    },
    palette::Palette,
    tokens::{
        chrome::Spacing,
        menus::{APP_MENU, AppMenuTokens, MenuPalette, MenuTokens},
        search::SearchPalette,
        settings::{SETTINGS, SettingsPalette, SettingsTokens},
        tooltip::TooltipPalette,
    },
};

/// Text on light surfaces.
const DARK_INK: Rgba = argb(0xCC00_0006);
const LIGHT_INK: Rgba = rgb(0xFF_FFFF);
const DIMMED: f32 = 0.55;
const DISABLED: f32 = 0.5;

/// 11 pt, and the captions at 82% of it.
const BODY: f32 = 14.67;
const CAPTION: f32 = 12.0;

/// One appearance's surfaces. Everything drawn on them is its ink at a
/// fraction.
struct Surfaces {
    ink: Rgba,
    window: Rgba,
    /// The frame around the page: the sidebar and the header bar.
    frame: Rgba,
    card: Rgba,
    /// The line between two surfaces, or two rows of a card.
    shade: Rgba,
    popover: Rgba,
    popover_edge: Rgba,
    link: Rgba,
    /// The chosen segment, and other raised toggles.
    raised: Rgba,
}

const fn colors(surfaces: &Surfaces) -> LookColors {
    let Surfaces {
        ink,
        window,
        frame,
        card,
        shade,
        popover,
        popover_edge,
        link,
        raised,
    } = *surfaces;
    LookColors {
        chrome: Palette {
            text: ink,
            text_muted: wash(ink, DIMMED),
            icon: ink,
            workspace_icon: ink,
            tab_hover: wash(ink, 0.07),
            tab_active: wash(ink, 0.10),
            tab_active_shadow: CLEAR,
            pill: wash(ink, 0.10),
            pill_hover: wash(ink, 0.13),
            button_hover: wash(ink, 0.07),
            button_pressed: wash(ink, 0.16),
            favorite: wash(ink, 0.10),
            favorite_hover: wash(ink, 0.15),
            favorite_selected_hover: wash(ink, 0.35),
            favorite_active_border: CLEAR,
            separator: wash(ink, 0.15),
            tab_separator: wash(ink, 0.15),
            card_border: shade,
            card_shadow: argb(0x1700_0000),
            overlay: popover,
            overlay_border: popover_edge,
            selection: wash(ink, 0.10),
            page_background: window,
            gradient_base: frame,
            window_background: frame,
            menu_disabled: wash(ink, DISABLED),
            gradient_mix_top: 0.4,
            gradient_mix_bottom: 0.25,
        },
        menu: MenuPalette {
            background: popover,
            border: popover_edge,
            separator: wash(ink, 0.15),
        },
        search: SearchPalette {
            background: popover,
            border: popover_edge,
            input: ink,
            text: ink,
            description: wash(ink, DIMMED),
            url: link,
            hover: wash(ink, 0.07),
            selected_text: ink,
        },
        settings: SettingsPalette {
            background: window,
            border: shade,
            surface: card,
            foreground: ink,
            secondary: wash(ink, DIMMED),
        },
        tooltip: TooltipPalette {
            background: argb(0xCC00_0006),
            border: argb(0x1AFF_FFFF),
            text: rgb(0xFF_FFFF),
        },
        button: ControlFill {
            rest: wash(ink, 0.10),
            hover: wash(ink, 0.15),
            pressed: wash(ink, 0.30),
            border: CLEAR,
            accent_on_hover: false,
        },
        field: ControlFill {
            rest: wash(ink, 0.10),
            hover: wash(ink, 0.10),
            pressed: wash(ink, 0.10),
            border: CLEAR,
            accent_on_hover: false,
        },
        track: ControlFill {
            rest: wash(ink, 0.15),
            hover: wash(ink, 0.20),
            pressed: wash(ink, 0.25),
            border: CLEAR,
            accent_on_hover: false,
        },
        thumb: rgb(0xFF_FFFF),
        groove: wash(ink, 0.10),
        segment: raised,
        text_selection: 0.30,
        rim: None,
    }
}

/// GNOME's look.
pub static STYLE: LookStyle = LookStyle {
    corners: Corners {
        menu: px(15.0),
        menu_item: px(9.0),
        popover: px(15.0),
        dialog: px(15.0),
        card: px(12.0),
        row: px(9.0),
        button: px(9.0),
        toolbar_button: px(9.0),
        field: px(9.0),
        address: px(9.0),
        small: px(6.0),
        tooltip: px(9.0),
        toast: px(15.0),
        tile: px(12.0),
    },
    spacing: Spacing {
        pill_height: px(34.0),
        field_height: px(34.0),
        tab_icon_gap: px(8.0),
        separator_inset: px(0.0),
        favorite_gap: px(6.0),
        ..Spacing::KRYPTON
    },
    text: TextSizes {
        body: px(BODY),
        small: px(CAPTION),
    },
    accent: rgb(0x35_84E4),
    selection_opacity: 0.25,
    light: colors(&Surfaces {
        ink: DARK_INK,
        window: rgb(0xFA_FAFB),
        frame: rgb(0xEB_EBED),
        card: rgb(0xFF_FFFF),
        shade: argb(0x1200_0006),
        popover: rgb(0xFF_FFFF),
        popover_edge: argb(0x0D00_0000),
        link: rgb(0x04_61BE),
        raised: rgb(0xFF_FFFF),
    }),
    dark: colors(&Surfaces {
        ink: LIGHT_INK,
        window: rgb(0x22_2226),
        frame: rgb(0x2E_2E32),
        card: argb(0x14FF_FFFF),
        shade: argb(0x5C00_0006),
        popover: rgb(0x36_363A),
        popover_edge: argb(0x12FF_FFFF),
        link: rgb(0x81_D0FF),
        raised: argb(0x33FF_FFFF),
    }),
    sizes: LookSizes {
        menu: MenuTokens {
            border_width: px(1.0),
            radius: px(15.0),
            padding: px(6.0),
        },
        app_menu: AppMenuTokens {
            app_frame_padding: px(6.0),
            app_row_min_height: px(32.0),
            row_padding_inline: px(12.0),
            row_padding_block: px(6.0),
            row_margin_inline: px(0.0),
            row_margin_block: px(0.0),
            row_radius: px(9.0),
            icon_gap: px(9.0),
            separator_margin_block: px(6.0),
            separator_margin_inline: px(0.0),
            accelerator_opacity: DIMMED,
            shortcut_size: px(12.0),
            disabled_opacity: DISABLED,
            ..APP_MENU
        },
        settings: SettingsTokens {
            row_height: px(50.0),
            row_min_height: px(50.0),
            row_padding: px(8.0),
            row_inset: px(12.0),
            section_gap: px(24.0),
            heading_gap: px(12.0),
            heading_size: px(16.0),
            button_min_height: px(34.0),
            button_padding_inline: px(17.0),
            toggle_width: px(46.0),
            navigation_item_height: px(36.0),
            navigation_icon_size: px(16.0),
            card_radius: px(12.0),
            title_bar_height: px(46.0),
            ..SETTINGS
        },
    },
    menu_rows: [
        menu_row(28.0, 10.0, 13.0, 14.0, 8.0),
        menu_row(32.0, 12.0, 14.0, 16.0, 9.0),
        menu_row(36.0, 12.0, 14.0, 16.0, 9.0),
    ],
    menu_highlight: MenuHighlight::Wash {
        hover: 0.10,
        pressed: 0.19,
    },
    switch: SwitchSizes {
        width: px(46.0),
        height: px(26.0),
        thumb_width: px(20.0),
        thumb_height: px(20.0),
        inset: px(3.0),
        border: px(0.0),
    },
    segments: SegmentSizes {
        height: px(34.0),
        inset: px(3.0),
        gap: px(3.0),
        radius: px(9.0),
        item_radius: px(6.0),
        padding: px(14.0),
    },
    slider: SliderSizes {
        track: px(10.0),
        thumb_width: px(20.0),
        thumb_height: px(20.0),
    },
    navigation_bar: false,
    focus: FocusStyle {
        width: px(2.0),
        offset: px(-2.0),
        opacity: 0.5,
    },
    captions: CaptionSizes {
        shape: CaptionShape::Filled {
            rest: 0.10,
            hover: 0.15,
            pressed: 0.30,
            inactive: 0.5,
        },
        button: px(24.0),
        icon: px(16.0),
    },
};
