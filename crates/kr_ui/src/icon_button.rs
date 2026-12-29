//! Reusable chrome/toolbar/tab square icon button (`xaml_factory.hpp`,
//! `icon_view.cpp:559-572`).

mod reveal;

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, IntoElement, Pixels, RenderOnce, Rgba,
    Role, SharedString, Window, div,
};

use crate::icon::{Icon, IconArtwork, IconSurface, IconView};
use crate::{ActiveTheme as _, FocusStop, HoverFill, HoverLink, IconPack};

/// What a click on the button runs.
type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A square button showing one vector icon, announced to screen readers by its
/// localized label.
#[derive(IntoElement)]
pub struct IconButton {
    face: Face,
    revealed_by: Option<HoverLink>,
    on_click: Option<ClickHandler>,
}

/// Everything that decides how the button looks.
#[derive(Clone, PartialEq)]
struct Face {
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
    focus: Option<FocusHandle>,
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
            face: Face {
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
                focus: None,
            },
            revealed_by: None,
            on_click: None,
        }
    }

    /// Sets the square hit-target size in DIPs (defaults to the theme's button size).
    #[must_use]
    pub fn size(mut self, size: Pixels) -> Self {
        self.face.size = Some(size);
        self
    }

    /// Sets the inner vector icon size in DIPs (defaults to the theme's icon size).
    #[must_use]
    pub fn icon_size(mut self, size: Pixels) -> Self {
        self.face.icon_size = Some(size);
        self
    }

    /// Overrides the icon ink colour (defaults to `theme.chrome_ink.icon`).
    #[must_use]
    pub fn color(mut self, color: Rgba) -> Self {
        self.face.color = Some(color);
        self
    }

    /// Selects whether the icon follows the user's pack or stays fixed on Fluent.
    #[must_use]
    pub fn artwork(mut self, artwork: IconArtwork) -> Self {
        self.face.artwork = artwork;
        self
    }

    /// Overrides the rendered [`IconPack`].
    #[must_use]
    pub fn pack(mut self, pack: IconPack) -> Self {
        self.face.pack_override = Some(pack);
        self
    }

    /// Selects the surface for contrast-checked two-tone accents.
    #[must_use]
    pub fn surface(mut self, surface: IconSurface) -> Self {
        self.face.surface = surface;
        self
    }

    /// Marks the button enabled or disabled. Disabled buttons suppress clicks
    /// and two-tone accents (`icon_view.cpp:450-463`).
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.face.enabled = enabled;
        self
    }

    /// Highlights the button in its active/toggled state.
    #[must_use]
    pub fn active(mut self, active: bool) -> Self {
        self.face.active = active;
        self
    }

    /// Shows the icon alone, with no fill under the pointer.
    #[must_use]
    pub fn plain(mut self) -> Self {
        self.face.plain = true;
        self
    }

    /// Lets Tab reach the button while it is enabled.
    #[must_use]
    pub fn tab_stop(mut self) -> Self {
        self.face.tab_stop = true;
        self
    }

    /// Lets Tab reach the button through a focus handle the caller keeps.
    #[must_use]
    pub fn focus_handle(mut self, handle: FocusHandle) -> Self {
        self.face.focus = Some(handle);
        self.tab_stop()
    }

    /// Shows the button only with the highlight that holds `link`, and fades
    /// it along.
    #[must_use]
    pub fn revealed_by(mut self, link: HoverLink) -> Self {
        self.revealed_by = Some(link);
        self
    }

    /// Registers the click handler (invoked only while enabled).
    #[must_use]
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        match self.revealed_by {
            Some(link) => reveal::button(self.face, link, self.on_click, window, cx),
            None => self.face.button(self.on_click, cx),
        }
    }
}

impl Face {
    fn side(&self, cx: &App) -> Pixels {
        self.size.unwrap_or_else(|| cx.theme().spacing.button_size)
    }

    fn button(self, on_click: Option<ClickHandler>, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let hover = theme.palette.button_hover;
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
        let lit = self.active && self.enabled;
        let button = div()
            .id(self.id.clone())
            .role(Role::Button)
            .aria_label(self.label.clone())
            .size(self.side(cx))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(radius)
            .when(lit && self.plain, |el| el.bg(hover))
            .when(self.enabled && !self.plain, |el| {
                let fill = HoverFill::button(hover, radius).pressed(theme.palette.button_pressed);
                el.child(if lit { fill.base(hover) } else { fill })
            })
            .when(self.enabled, |button| {
                button.when_some(on_click, |button, handler| {
                    button.on_click(move |event, window, cx| handler(event, window, cx))
                })
            })
            .child(icon);
        if stop {
            let stop = FocusStop::new(button, radius);
            match self.focus {
                Some(handle) => stop.handle(handle),
                None => stop,
            }
            .into_any_element()
        } else {
            button.into_any_element()
        }
    }
}
