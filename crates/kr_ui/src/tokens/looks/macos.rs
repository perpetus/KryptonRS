//! A Mac's application style: capsules, glass, and flat controls for values.
//!
//! Component sizes, the glass tints and the flat control fills are ported from
//! Liqui Design (MIT, see `THIRD_PARTY_NOTICES.md`). The window's frame and the
//! solid surfaces are Krypton's own.

use gpui::{Rgba, px};

use super::{CLEAR, menu_row};
use crate::{
    color::{argb, rgb, wash},
    look::{
        CaptionShape, CaptionSizes, ControlFill, Corners, FocusStyle, LookColors, LookSizes,
        LookStyle, MenuHighlight, RimLight, SegmentSizes, SliderSizes, SwitchSizes, TextSizes,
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

const BODY: f32 = 13.0;
const SMALL: f32 = 11.0;

/// One appearance's surfaces and control fills.
struct Surfaces {
    ink: Rgba,
    dimmed: Rgba,
    window: Rgba,
    frame: Rgba,
    card: Rgba,
    popover: Rgba,
    edge: Rgba,
    link: Rgba,
    /// The open tab and the selected row, in the text colour.
    selected: f32,
    control: Rgba,
    control_hover: Rgba,
    control_edge: Rgba,
    segment: Rgba,
    text_selection: f32,
    rim: RimLight,
}

const fn colors(surfaces: &Surfaces) -> LookColors {
    let Surfaces {
        ink,
        dimmed,
        window,
        frame,
        card,
        popover,
        edge,
        link,
        selected,
        control,
        control_hover,
        control_edge,
        segment,
        text_selection,
        rim,
    } = *surfaces;
    let button = ControlFill {
        rest: control,
        hover: control_hover,
        pressed: wash(ink, 0.14),
        border: control_edge,
        accent_on_hover: false,
    };
    LookColors {
        chrome: Palette {
            text: ink,
            text_muted: dimmed,
            icon: ink,
            workspace_icon: ink,
            tab_hover: wash(ink, selected * 0.5),
            tab_active: wash(ink, selected),
            tab_active_shadow: CLEAR,
            pill: wash(ink, 0.07),
            pill_hover: wash(ink, 0.10),
            button_hover: wash(ink, 0.08),
            button_pressed: wash(ink, 0.15),
            favorite: wash(ink, 0.07),
            favorite_hover: wash(ink, 0.11),
            favorite_selected_hover: wash(ink, 0.20),
            favorite_active_border: CLEAR,
            separator: wash(ink, 0.12),
            tab_separator: wash(ink, 0.12),
            card_border: edge,
            card_shadow: argb(0x2900_0000),
            overlay: popover,
            overlay_border: edge,
            selection: wash(ink, 0.10),
            page_background: window,
            gradient_base: frame,
            window_background: frame,
            menu_disabled: wash(ink, 0.45),
            gradient_mix_top: 0.4,
            gradient_mix_bottom: 0.25,
        },
        menu: MenuPalette {
            background: popover,
            border: edge,
            separator: wash(ink, 0.12),
        },
        search: SearchPalette {
            background: popover,
            border: edge,
            input: ink,
            text: ink,
            description: dimmed,
            url: link,
            hover: wash(ink, 0.06),
            selected_text: rgb(0xFF_FFFF),
        },
        settings: SettingsPalette {
            background: window,
            border: edge,
            surface: card,
            foreground: ink,
            secondary: dimmed,
        },
        tooltip: TooltipPalette {
            background: popover,
            border: edge,
            text: ink,
        },
        button,
        field: ControlFill {
            hover: control,
            pressed: control,
            ..button
        },
        track: ControlFill {
            rest: argb(0x7894_949F),
            hover: argb(0x8594_949F),
            pressed: argb(0x9994_949F),
            border: CLEAR,
            accent_on_hover: false,
        },
        thumb: rgb(0xFF_FFFF),
        groove: wash(ink, 0.07),
        segment,
        text_selection,
        rim: Some(rim),
    }
}

/// A Mac's look.
pub static STYLE: LookStyle = LookStyle {
    corners: Corners {
        menu: px(12.0),
        menu_item: px(6.0),
        popover: px(18.0),
        dialog: px(22.0),
        card: px(12.0),
        row: px(8.0),
        button: px(14.0),
        toolbar_button: px(15.0),
        field: px(9.0),
        address: px(16.0),
        small: px(5.0),
        tooltip: px(5.0),
        toast: px(18.0),
        tile: px(12.0),
    },
    spacing: Spacing {
        pill_height: px(32.0),
        field_height: px(32.0),
        tab_icon_gap: px(6.0),
        close_button_size: px(20.0),
        separator_inset: px(4.0),
        favorite_gap: px(6.0),
        ..Spacing::KRYPTON
    },
    text: TextSizes {
        body: px(BODY),
        small: px(SMALL),
    },
    accent: rgb(0x00_88FF),
    selection_opacity: 1.0,
    light: colors(&Surfaces {
        ink: argb(0xD900_0000),
        dimmed: argb(0x8000_0000),
        window: rgb(0xF7_F7F8),
        frame: rgb(0xEC_ECEE),
        card: rgb(0xFF_FFFF),
        popover: rgb(0xF9_F9FA),
        edge: argb(0x1A00_0000),
        link: rgb(0x00_68D6),
        selected: 0.105,
        control: argb(0xB8FF_FFFF),
        control_hover: rgb(0xFF_FFFF),
        control_edge: argb(0x291C_1C28),
        segment: rgb(0xFF_FFFF),
        text_selection: 0.30,
        rim: RimLight {
            line: 0.85,
            depth: px(2.0),
            glow: 0.50,
        },
    }),
    dark: colors(&Surfaces {
        ink: argb(0xD9FF_FFFF),
        dimmed: argb(0x8CFF_FFFF),
        window: rgb(0x21_2123),
        frame: rgb(0x2A_2A2D),
        card: argb(0x0DFF_FFFF),
        popover: rgb(0x2C_2C2F),
        edge: argb(0x1FFF_FFFF),
        link: rgb(0x5A_B4FF),
        selected: 0.15,
        control: argb(0x4D7E_8092),
        control_hover: argb(0x667E_8092),
        control_edge: argb(0x38FF_FFFF),
        segment: argb(0x40FF_FFFF),
        text_selection: 0.50,
        rim: RimLight {
            line: 0.32,
            depth: px(1.0),
            glow: 0.10,
        },
    }),
    sizes: LookSizes {
        menu: MenuTokens {
            border_width: px(1.0),
            radius: px(12.0),
            padding: px(6.0),
        },
        app_menu: AppMenuTokens {
            app_frame_padding: px(6.0),
            app_row_min_height: px(28.0),
            row_padding_inline: px(8.0),
            row_padding_block: px(4.0),
            row_margin_inline: px(0.0),
            row_margin_block: px(0.0),
            row_radius: px(6.0),
            icon_gap: px(8.0),
            separator_margin_block: px(5.0),
            separator_margin_inline: px(8.0),
            accelerator_opacity: 0.41,
            shortcut_size: px(14.0),
            ..APP_MENU
        },
        settings: SettingsTokens {
            row_height: px(40.0),
            row_min_height: px(40.0),
            row_padding: px(6.0),
            row_inset: px(12.0),
            section_gap: px(20.0),
            heading_gap: px(8.0),
            heading_size: px(16.0),
            button_min_height: px(28.0),
            button_padding_inline: px(14.0),
            toggle_width: px(40.0),
            navigation_item_height: px(32.0),
            navigation_icon_size: px(18.0),
            card_radius: px(12.0),
            title_bar_height: px(44.0),
            ..SETTINGS
        },
    },
    menu_rows: [
        menu_row(22.0, 8.0, 12.0, 14.0, 7.0),
        menu_row(24.0, 8.0, 14.0, 16.0, 8.0),
        menu_row(28.0, 8.0, 14.0, 16.0, 8.0),
    ],
    menu_highlight: MenuHighlight::Accent,
    switch: SwitchSizes {
        width: px(40.0),
        height: px(18.0),
        thumb_width: px(24.0),
        thumb_height: px(14.0),
        inset: px(2.0),
        border: px(0.0),
    },
    segments: SegmentSizes {
        height: px(32.0),
        inset: px(3.0),
        gap: px(2.0),
        radius: px(16.0),
        item_radius: px(13.0),
        padding: px(12.0),
    },
    slider: SliderSizes {
        track: px(8.0),
        thumb_width: px(25.0),
        thumb_height: px(16.0),
    },
    navigation_bar: false,
    focus: FocusStyle {
        width: px(3.0),
        offset: px(0.0),
        opacity: 0.5,
    },
    captions: CaptionSizes {
        shape: CaptionShape::Dots {
            close: rgb(0xFF_5F57),
            minimize: rgb(0xFE_BC2E),
            maximize: rgb(0x28_C840),
            symbol: argb(0x8C00_0000),
            inactive: 0.18,
        },
        button: px(13.0),
        icon: px(8.0),
    },
};
