//! Plasma's application style: thin outlines, small radii, and an outline in
//! the accent wherever the pointer or the keyboard is.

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

/// 10 pt, and the small font at 8 pt.
const BODY: f32 = 13.33;
const SMALL: f32 = 11.0;

/// Colours of one of the two standard schemes.
struct Scheme {
    ink: Rgba,
    inactive: Rgba,
    window: Rgba,
    view: Rgba,
    button: Rgba,
    /// Title bar and toolbars.
    header: Rgba,
    /// The window colour a fifth of the way to the text.
    outline: Rgba,
    link: Rgba,
    tooltip: Rgba,
    /// The open tab, over the header.
    active: Rgba,
}

const fn colors(scheme: &Scheme) -> LookColors {
    let Scheme {
        ink,
        inactive,
        window,
        view,
        button,
        header,
        outline,
        link,
        tooltip,
        active,
    } = *scheme;
    let control = ControlFill {
        rest: button,
        hover: button,
        pressed: wash(ink, 0.125),
        border: outline,
        accent_on_hover: true,
    };
    LookColors {
        chrome: Palette {
            text: ink,
            text_muted: inactive,
            icon: ink,
            workspace_icon: ink,
            tab_hover: wash(ink, 0.07),
            tab_active: active,
            tab_active_shadow: CLEAR,
            pill: view,
            pill_hover: view,
            button_hover: wash(ink, 0.08),
            button_pressed: wash(ink, 0.16),
            favorite: wash(ink, 0.07),
            favorite_hover: wash(ink, 0.125),
            favorite_selected_hover: active,
            favorite_active_border: outline,
            separator: outline,
            tab_separator: outline,
            card_border: outline,
            card_shadow: argb(0x2900_0000),
            overlay: window,
            overlay_border: outline,
            selection: wash(ink, 0.125),
            page_background: window,
            gradient_base: header,
            window_background: header,
            menu_disabled: wash(ink, 0.45),
            gradient_mix_top: 0.4,
            gradient_mix_bottom: 0.25,
        },
        menu: MenuPalette {
            background: window,
            border: outline,
            separator: outline,
        },
        search: SearchPalette {
            background: window,
            border: outline,
            input: ink,
            text: ink,
            description: inactive,
            url: link,
            hover: wash(ink, 0.07),
            selected_text: ink,
        },
        settings: SettingsPalette {
            background: window,
            border: outline,
            surface: view,
            foreground: ink,
            secondary: inactive,
        },
        tooltip: TooltipPalette {
            background: tooltip,
            border: outline,
            text: ink,
        },
        button: control,
        field: ControlFill {
            rest: view,
            hover: view,
            pressed: view,
            ..control
        },
        track: ControlFill {
            rest: wash(ink, 0.20),
            hover: wash(ink, 0.20),
            pressed: wash(ink, 0.25),
            border: outline,
            accent_on_hover: true,
        },
        thumb: button,
        groove: wash(ink, 0.06),
        segment: button,
        text_selection: 0.50,
        rim: None,
    }
}

/// Plasma's look.
pub static STYLE: LookStyle = LookStyle {
    corners: Corners {
        menu: px(5.0),
        menu_item: px(5.0),
        popover: px(5.0),
        dialog: px(5.0),
        card: px(5.0),
        row: px(5.0),
        button: px(5.0),
        toolbar_button: px(5.0),
        field: px(5.0),
        address: px(5.0),
        small: px(4.0),
        tooltip: px(5.0),
        toast: px(5.0),
        tile: px(5.0),
    },
    spacing: Spacing {
        pill_height: px(32.0),
        field_height: px(32.0),
        tab_icon_gap: px(6.0),
        separator_inset: px(0.0),
        ..Spacing::KRYPTON
    },
    text: TextSizes {
        body: px(BODY),
        small: px(SMALL),
    },
    accent: rgb(0x3D_AEE9),
    selection_opacity: 0.3,
    light: colors(&Scheme {
        ink: rgb(0x23_2629),
        inactive: rgb(0x70_7D8A),
        window: rgb(0xEF_F0F1),
        view: rgb(0xFF_FFFF),
        button: rgb(0xFC_FCFC),
        header: rgb(0xDE_E0E2),
        outline: rgb(0xC6_C8C9),
        link: rgb(0x29_80B9),
        tooltip: rgb(0xF7_F7F7),
        active: rgb(0xFC_FCFC),
    }),
    dark: colors(&Scheme {
        ink: rgb(0xFC_FCFC),
        inactive: rgb(0xA1_A9B1),
        window: rgb(0x20_2326),
        view: rgb(0x14_1618),
        button: rgb(0x29_2C30),
        header: rgb(0x29_2C30),
        outline: rgb(0x4C_4E51),
        link: rgb(0x1D_99F3),
        tooltip: rgb(0x29_2C30),
        active: rgb(0x20_2326),
    }),
    sizes: LookSizes {
        menu: MenuTokens {
            border_width: px(1.0),
            radius: px(5.0),
            padding: px(4.0),
        },
        app_menu: AppMenuTokens {
            app_frame_padding: px(4.0),
            app_row_min_height: px(30.0),
            row_padding_inline: px(8.0),
            row_padding_block: px(5.0),
            row_margin_inline: px(0.0),
            row_margin_block: px(0.0),
            row_radius: px(5.0),
            icon_gap: px(8.0),
            separator_margin_block: px(4.0),
            separator_margin_inline: px(0.0),
            accelerator_opacity: 0.7,
            shortcut_size: px(14.0),
            ..APP_MENU
        },
        settings: SettingsTokens {
            row_height: px(42.0),
            row_min_height: px(42.0),
            row_padding: px(6.0),
            row_inset: px(12.0),
            section_gap: px(20.0),
            heading_gap: px(8.0),
            heading_size: px(18.0),
            button_min_height: px(32.0),
            button_padding_inline: px(12.0),
            toggle_width: px(36.0),
            navigation_item_height: px(36.0),
            navigation_icon_size: px(22.0),
            card_radius: px(5.0),
            title_bar_height: px(32.0),
            ..SETTINGS
        },
    },
    menu_rows: [
        menu_row(26.0, 8.0, 12.0, 14.0, 6.0),
        menu_row(28.0, 8.0, 14.0, 16.0, 8.0),
        menu_row(32.0, 8.0, 14.0, 16.0, 8.0),
    ],
    menu_highlight: MenuHighlight::Outlined { fill: 0.3 },
    switch: SwitchSizes {
        width: px(36.0),
        height: px(20.0),
        thumb_width: px(18.0),
        thumb_height: px(18.0),
        inset: px(0.0),
        border: px(1.0),
    },
    segments: SegmentSizes {
        height: px(32.0),
        inset: px(0.0),
        gap: px(0.0),
        radius: px(5.0),
        item_radius: px(5.0),
        padding: px(12.0),
    },
    slider: SliderSizes {
        track: px(6.0),
        thumb_width: px(20.0),
        thumb_height: px(20.0),
    },
    navigation_bar: false,
    focus: FocusStyle {
        width: px(2.0),
        offset: px(0.0),
        opacity: 0.6,
    },
    captions: CaptionSizes {
        shape: CaptionShape::Plain {
            close: rgb(0xDA_4453),
            pressed: 0.7,
        },
        button: px(18.0),
        icon: px(18.0),
    },
};
