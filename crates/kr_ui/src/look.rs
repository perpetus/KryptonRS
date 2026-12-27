//! Desktop looks: how the same controls are drawn in the style of another
//! desktop.
//!
//! Krypton's own look has no [`LookStyle`]. Views read sizes from
//! [`Theme::sizes`](crate::Theme::sizes), and where a look needs a value of its
//! own, they name it and pass Krypton's along:
//!
//! ```ignore
//! .rounded(theme.corner(|corners| corners.card, SETTINGS.card_radius))
//! .bg(theme.paint(|colors| colors.button.rest, style.surface))
//! ```

use gpui::{Pixels, Rgba, px};

use crate::{
    Appearance,
    palette::Palette,
    tokens::{
        chrome::{Radii, Spacing},
        looks,
        menus::{
            APP_MENU, AppMenuTokens, MENU, MenuDensity, MenuDensityMetrics, MenuPalette, MenuTokens,
        },
        search::SearchPalette,
        settings::{SETTINGS, SettingsPalette, SettingsTokens},
        tooltip::TooltipPalette,
    },
};

/// The desktop whose controls the interface draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    /// Krypton's own look.
    #[default]
    Windows,
    MacOs,
    Gnome,
    Plasma,
}

impl Look {
    /// The look's own values, or `None` where Krypton's tokens apply.
    #[must_use]
    pub const fn style(self) -> Option<&'static LookStyle> {
        match self {
            Self::Windows => None,
            Self::MacOs => Some(&looks::macos::STYLE),
            Self::Gnome => Some(&looks::gnome::STYLE),
            Self::Plasma => Some(&looks::plasma::STYLE),
        }
    }

    /// The chrome's colours, without a Space's theme or high contrast.
    #[must_use]
    pub fn palette(self, appearance: Appearance) -> Palette {
        self.style().map_or_else(
            || match appearance {
                Appearance::Light => Palette::light(),
                Appearance::Dark => Palette::dark(),
            },
            |style| style.colors(appearance).chrome,
        )
    }
}

/// What a look draws differently from Krypton's own.
#[derive(Debug)]
pub struct LookStyle {
    pub corners: Corners,
    pub spacing: Spacing,
    pub text: TextSizes,
    /// The accent when neither the Space nor the system has one.
    pub accent: Rgba,
    /// How strongly the accent fills a selected search result.
    pub selection_opacity: f32,
    pub light: LookColors,
    pub dark: LookColors,
    pub sizes: LookSizes,
    /// Rows for the minimal, compact and normal densities.
    pub menu_rows: [MenuDensityMetrics; 3],
    pub menu_highlight: MenuHighlight,
    pub switch: SwitchSizes,
    pub segments: SegmentSizes,
    pub slider: SliderSizes,
    /// Whether an accent bar marks the open Settings page.
    pub navigation_bar: bool,
    pub focus: FocusStyle,
    pub captions: CaptionSizes,
}

impl LookStyle {
    #[must_use]
    pub const fn colors(&self, appearance: Appearance) -> &LookColors {
        match appearance {
            Appearance::Light => &self.light,
            Appearance::Dark => &self.dark,
        }
    }

    #[must_use]
    pub const fn menu_row(&self, density: MenuDensity) -> MenuDensityMetrics {
        let [minimal, compact, normal] = self.menu_rows;
        match density {
            MenuDensity::Minimal => minimal,
            MenuDensity::Compact => compact,
            MenuDensity::Normal => normal,
        }
    }
}

/// Token tables that a look can replace.
#[derive(Clone, Copy, Debug)]
pub struct LookSizes {
    pub menu: MenuTokens,
    pub app_menu: AppMenuTokens,
    pub settings: SettingsTokens,
}

impl LookSizes {
    /// Krypton's own tables.
    pub const KRYPTON: Self = Self {
        menu: MENU,
        app_menu: APP_MENU,
        settings: SETTINGS,
    };
}

/// Corner radii by what they round, before the Corners setting scales them.
#[derive(Clone, Copy, Debug)]
pub struct Corners {
    pub menu: Pixels,
    pub menu_item: Pixels,
    /// Panels, previews, editors and the search box.
    pub popover: Pixels,
    pub dialog: Pixels,
    /// Cards that group rows.
    pub card: Pixels,
    /// Tabs, folders and list rows.
    pub row: Pixels,
    pub button: Pixels,
    pub toolbar_button: Pixels,
    pub field: Pixels,
    pub address: Pixels,
    /// Chips, badges, and the frames around icons.
    pub small: Pixels,
    pub tooltip: Pixels,
    pub toast: Pixels,
    /// Large tiles, such as Essentials.
    pub tile: Pixels,
}

impl Corners {
    /// The same corners by the names of the theme's own radii.
    #[must_use]
    pub const fn radii(&self) -> Radii {
        Radii {
            card: self.card,
            tab: self.row,
            pill: self.address,
            favorite: self.tile,
            button: self.toolbar_button,
            overlay: self.popover,
            compact_page: self.row,
            minimal_page: self.row,
            compact_reveal: self.card,
            control_resource: self.small,
            overlay_resource: self.menu,
        }
    }
}

/// The look's text sizes. Tokens keep Krypton's sizes, and [`TextSizes::map`]
/// turns them into the look's.
#[derive(Clone, Copy, Debug)]
pub struct TextSizes {
    pub body: Pixels,
    /// Captions and secondary lines.
    pub small: Pixels,
}

impl TextSizes {
    /// Maps a size from a scale whose own text sizes are `from`: exactly at
    /// both sizes, evenly between them and in proportion outside.
    #[must_use]
    pub fn map(self, size: Pixels, from: Self) -> Pixels {
        let (value, small, body) = (f32::from(size), f32::from(from.small), f32::from(from.body));
        let (to_small, to_body) = (f32::from(self.small), f32::from(self.body));
        px(if value >= body {
            value * to_body / body
        } else if value <= small {
            value * to_small / small
        } else {
            to_small + (value - small) / (body - small) * (to_body - to_small)
        })
    }
}

/// The colours of one appearance.
#[derive(Clone, Copy, Debug)]
pub struct LookColors {
    pub chrome: Palette,
    pub menu: MenuPalette,
    pub search: SearchPalette,
    pub settings: SettingsPalette,
    pub tooltip: TooltipPalette,
    pub button: ControlFill,
    pub field: ControlFill,
    /// A switch or slider track that isn't filled with the accent.
    pub track: ControlFill,
    pub thumb: Rgba,
    /// The groove and the chosen segment of a segmented control.
    pub groove: Rgba,
    pub segment: Rgba,
    /// How strongly the accent fills selected text.
    pub text_selection: f32,
    /// The light on the edges of popups and dialogs.
    pub rim: Option<RimLight>,
}

/// Light along the upper and lower edges of a glass surface.
#[derive(Clone, Copy, Debug)]
pub struct RimLight {
    /// The opacity of the bright line at the edge.
    pub line: f32,
    /// How far that line reaches in, the surface's outline included.
    pub depth: Pixels,
    /// The opacity of the glow inside it.
    pub glow: f32,
}

/// A control's fill in each state, and its outline.
#[derive(Clone, Copy, Debug)]
pub struct ControlFill {
    pub rest: Rgba,
    pub hover: Rgba,
    pub pressed: Rgba,
    pub border: Rgba,
    /// Whether the outline takes the accent under the pointer.
    pub accent_on_hover: bool,
}

/// How a menu marks the row under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuHighlight {
    /// A wash of the text colour, by its opacity when hovered and pressed.
    Wash { hover: f32, pressed: f32 },
    /// The accent, with text that contrasts with it.
    Accent,
    /// The accent at `fill` opacity inside an accent outline.
    Outlined { fill: f32 },
}

#[derive(Clone, Copy, Debug)]
pub struct SwitchSizes {
    pub width: Pixels,
    pub height: Pixels,
    pub thumb_width: Pixels,
    pub thumb_height: Pixels,
    /// Space between the thumb and the track's end.
    pub inset: Pixels,
    pub border: Pixels,
}

#[derive(Clone, Copy, Debug)]
pub struct SegmentSizes {
    pub height: Pixels,
    pub inset: Pixels,
    pub gap: Pixels,
    pub radius: Pixels,
    pub item_radius: Pixels,
    pub padding: Pixels,
}

#[derive(Clone, Copy, Debug)]
pub struct SliderSizes {
    pub track: Pixels,
    pub thumb_width: Pixels,
    pub thumb_height: Pixels,
}

#[derive(Clone, Copy, Debug)]
pub struct FocusStyle {
    pub width: Pixels,
    /// Space between the control and the ring; negative draws inside it.
    pub offset: Pixels,
    pub opacity: f32,
}

/// Window buttons that the interface draws itself.
#[derive(Clone, Copy, Debug)]
pub struct CaptionSizes {
    pub shape: CaptionShape,
    /// The drawn button.
    pub button: Pixels,
    pub icon: Pixels,
}

/// How the window buttons are drawn.
#[derive(Clone, Copy, Debug)]
pub enum CaptionShape {
    /// Round buttons, filled with the bar's ink at these opacities.
    Filled {
        rest: f32,
        hover: f32,
        pressed: f32,
        /// The opacity of the buttons in a window that isn't active.
        inactive: f32,
    },
    /// Coloured dots that show their symbols under the pointer.
    Dots {
        close: Rgba,
        minimize: Rgba,
        maximize: Rgba,
        symbol: Rgba,
        /// The ink's opacity in a window that isn't active.
        inactive: f32,
    },
    /// Symbols alone. The one under the pointer gets a disc of the bar's ink,
    /// or of `close`.
    Plain { close: Rgba, pressed: f32 },
}
