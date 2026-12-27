//! Reusable chrome/toolbar/tab square icon button (`xaml_factory.hpp`,
//! `icon_view.cpp:559-572`).

use gpui::prelude::*;
use gpui::{
    App, ClickEvent, ElementId, IntoElement, Pixels, RenderOnce, Rgba, Role, SharedString, Window,
    div,
};

use crate::icon::{Icon, IconArtwork, IconSurface, IconView};
use crate::{ActiveTheme as _, FocusStop, IconPack};

/// What a click on the button runs.
type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A square button showing one vector icon, announced to screen readers by its
/// localized label.
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: Icon,
    label: SharedString,
    size: Option<Pixels>,
    icon_size: Option<Pixels>,
    color: Option<Rgba>,
    artwork: IconArtwork,
    pack_override: Option<IconPack>,
    surface: IconSurface,
    enabled: bool,
    active: bool,
    plain: bool,
    tab_stop: bool,
    revealed_by: Option<SharedString>,
    on_click: Option<ClickHandler>,
}

impl IconButton {
    /// `label` names the button for screen readers. Resolve it from Fluent in
    /// `render`.
    #[must_use]
    pub fn new(
        id: impl Into<ElementId>,
        icon: impl Into<Icon>,
        label: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            icon: icon.into(),
            label: label.into(),
            size: None,
            icon_size: None,
            color: None,
            artwork: IconArtwork::SelectedPack,
            pack_override: None,
            surface: IconSurface::Chrome,
            enabled: true,
            active: false,
            plain: false,
            tab_stop: false,
            revealed_by: None,
            on_click: None,
        }
    }

    /// Sets the square hit-target size in DIPs (defaults to the theme's button size).
    #[must_use]
    pub fn size(mut self, size: Pixels) -> Self {
        self.size = Some(size);
        self
    }

    /// Sets the inner vector icon size in DIPs (defaults to the theme's icon size).
    #[must_use]
    pub fn icon_size(mut self, size: Pixels) -> Self {
        self.icon_size = Some(size);
        self
    }

    /// Overrides the icon ink colour (defaults to `theme.chrome_ink.icon`).
    #[must_use]
    pub fn color(mut self, color: Rgba) -> Self {
        self.color = Some(color);
        self
    }

    /// Selects whether the icon follows the user's pack or stays fixed on Fluent.
    #[must_use]
    pub fn artwork(mut self, artwork: IconArtwork) -> Self {
        self.artwork = artwork;
        self
    }

    /// Overrides the rendered [`IconPack`].
    #[must_use]
    pub fn pack(mut self, pack: IconPack) -> Self {
        self.pack_override = Some(pack);
        self
    }

    /// Selects the surface for contrast-checked two-tone accents.
    #[must_use]
    pub fn surface(mut self, surface: IconSurface) -> Self {
        self.surface = surface;
        self
    }

    /// Marks the button enabled or disabled. Disabled buttons suppress clicks
    /// and two-tone accents (`icon_view.cpp:450-463`).
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Highlights the button in its active/toggled state.
    #[must_use]
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Shows the icon alone, with no fill under the pointer.
    #[must_use]
    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }

    /// Lets Tab reach the button while it is enabled.
    #[must_use]
    pub fn tab_stop(mut self) -> Self {
        self.tab_stop = true;
        self
    }

    /// Keeps the button hidden until the pointer is over the element that
    /// declared `group`.
    #[must_use]
    pub fn revealed_by(mut self, group: impl Into<SharedString>) -> Self {
        self.revealed_by = Some(group.into());
        self
    }

    /// Registers the click handler (invoked only while enabled).
    #[must_use]
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let hover = theme.palette.button_hover;
        let pressed = theme.palette.button_pressed;
        let ink = if self.enabled {
            self.color.unwrap_or(theme.chrome_ink.icon)
        } else {
            theme.palette.menu_disabled
        };

        let mut icon = IconView::new(self.icon)
            .size(self.icon_size.unwrap_or(theme.spacing.icon_size))
            .color(ink)
            .artwork(self.artwork)
            .surface(self.surface)
            .enabled(self.enabled)
            .animate_artwork_changes();
        if let Some(pack) = self.pack_override {
            icon = icon.pack(pack);
        }

        let radius = theme.resolve_radius(theme.radii.button);
        let stop = self.tab_stop && self.enabled;
        let button = div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.label)
            .size(self.size.unwrap_or(theme.spacing.button_size))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(radius)
            .when(self.active && self.enabled, |el| el.bg(hover))
            .when(self.enabled && !self.plain, |el| {
                el.hover(move |style| style.bg(hover))
                    .active(move |style| style.bg(pressed))
            })
            .when_some(self.revealed_by, |button, group| {
                button.invisible().group_hover(group, Styled::visible)
            })
            .when(self.enabled, |button| {
                button.when_some(self.on_click, |button, handler| button.on_click(handler))
            })
            .child(icon);
        if stop {
            FocusStop::new(button, radius).into_any_element()
        } else {
            button.into_any_element()
        }
    }
}
