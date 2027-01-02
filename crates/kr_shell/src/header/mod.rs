//! Chrome header controls: navigation cluster, sidebar/compact toggle, inline
//! address pill, seamless toolbar palette resolution, and top chrome host
//! (ported from `chrome_header.cpp` and `top_chrome.cpp`).

pub(crate) mod address_pill;
mod chat_button;
pub(crate) mod drawn_captions;
pub(crate) mod quick_bar;
pub(crate) mod seamless_motion;
pub(crate) mod tab_closing;
pub(crate) mod tab_icon_slot;
pub(crate) mod tab_motion;
pub(crate) mod tab_strip;
pub(crate) mod tab_strip_shapes;
pub(crate) mod top_chrome;
pub(crate) mod window_buttons;

use std::{cell::RefCell, rc::Rc};

use gpui::prelude::*;
use gpui::{
    AnyElement, App, ClickEvent, Entity, Font, FontWeight, IntoElement, Pixels, Rgba, SharedString,
    WeakEntity, Window, div, px,
};
use kr_core::{
    core::color::Color,
    layout::{
        drawn_captions::CaptionHome,
        horizontal_layout::{centered_address_bounds, compact_address_width},
        shell_layout::ShellLayout,
    },
    model::{
        layout::{SidebarToggle, TabLayout, ToolbarLayout},
        menu::MenuKind,
        navigation::{NavCommand, NavState},
        window::{AnchorTarget, Element},
    },
    presentation::{
        address::{AddressDisplayText, present_address},
        chrome_layout::page_toolbar_palette,
    },
};
use kr_i18n::t;
use kr_ui::{
    ActiveTheme as _, FadeTextCache, Icon, IconArtwork, IconButton, IconRole, IconSurface, Theme,
    tokens::chrome::ADDRESS_CONTROLS,
};

use crate::{
    Browser, ShellSession,
    address::progress::AddressProgressState,
    chrome::{
        backdrop::{core_color_to_rgba, rgba_to_core_color},
        caption_controls::{
            CaptionControlsCollector, address_anchor_probe, app_menu_anchor_probe,
            security_anchor_probe, sidebar_control_probe, toolbar_control_probe,
        },
        host_anchors::host_anchor_probe,
    },
    header::address_pill::{AddressPill, AddressPillColors},
    toolbar::ActionStrip,
};

/// Resolved toolbar ink & fill palette (`ChromeHeader::ApplyPagePalette`,
/// `chrome_header.cpp:1077-1105`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct ToolbarColors {
    pub(crate) icon: Rgba,
    pub(crate) text: Rgba,
    pub(crate) muted: Rgba,
    pub(crate) field: Rgba,
    pub(crate) hover: Rgba,
    pub(crate) pressed: Rgba,
    pub(crate) surface: IconSurface,
}

impl ToolbarColors {
    pub(crate) fn blend_ink(self, ink: kr_ui::ChromeInk) -> Self {
        if matches!(self.surface, IconSurface::Chrome) {
            Self {
                icon: ink.icon,
                text: ink.text,
                muted: ink.muted,
                field: ink.pill,
                ..self
            }
        } else {
            self
        }
    }

    /// Resolves either the page-matched seamless toolbar palette or the theme's
    /// default chrome ink. A page that reports no colour counts as the theme's
    /// page background, which is what the band shows then.
    #[must_use]
    pub(crate) fn resolve(
        theme: &Theme,
        seamless_page_color: Option<Color>,
        seamless_active: bool,
    ) -> Self {
        if seamless_active && !theme.system.high_contrast {
            let page_color = seamless_page_color
                .unwrap_or_else(|| rgba_to_core_color(theme.palette.page_background));
            let pal = page_toolbar_palette(page_color);
            let ink = core_color_to_rgba(pal.ink);
            return Self {
                icon: ink,
                text: ink,
                muted: Rgba { a: 0.72, ..ink },
                field: core_color_to_rgba(pal.field),
                hover: core_color_to_rgba(pal.hover),
                pressed: core_color_to_rgba(pal.pressed),
                surface: IconSurface::Toolbar,
            };
        }
        Self {
            icon: theme.chrome_ink.icon,
            text: theme.chrome_ink.text,
            muted: theme.chrome_ink.muted,
            field: theme.chrome_ink.pill,
            hover: theme.palette.tab_hover,
            pressed: theme.palette.button_pressed,
            surface: IconSurface::Chrome,
        }
    }
}

/// Renders the navigation buttons (`Back`, `Forward`, `Reload`/`Stop`)
/// matching `chrome_header.cpp:165-199, 1159-1185`.
pub(crate) fn render_navigation_buttons(
    session: &WeakEntity<ShellSession>,
    nav: &NavState,
    colors: ToolbarColors,
    theme: &Theme,
    collector: &Rc<RefCell<CaptionControlsCollector>>,
    single_sidebar: bool,
) -> AnyElement {
    let high_contrast = theme.system.high_contrast;
    let nav_btn = |id: &'static str,
                   role: IconRole,
                   artwork: IconArtwork,
                   label: SharedString,
                   enabled: bool,
                   command: NavCommand,
                   element: Element| {
        let session = session.clone();
        let color = if !enabled && high_contrast {
            colors.muted
        } else {
            colors.icon
        };
        let btn = IconButton::new(id, Icon::Role(role), label)
            .tab_stop()
            .artwork(artwork)
            .size(theme.spacing.button_size)
            .icon_size(theme.spacing.icon_size)
            .color(color)
            .surface(colors.surface)
            .enabled(enabled)
            .on_click(move |event, _, cx| {
                crate::session::commands::request(
                    &session,
                    kr_core::command::UiCommand::Navigation(
                        kr_core::command::navigation::NavigationAction::Step(command),
                    ),
                    crate::session::commands::click_origin(event.modifiers()),
                    cx,
                );
            });
        div()
            .relative()
            .flex_none()
            .mx(theme.spacing.button_margin)
            .when(!enabled && !high_contrast, |el| {
                el.opacity(ADDRESS_CONTROLS.navigation_disabled_opacity)
            })
            .child(host_anchor_probe(
                Rc::clone(collector),
                single_sidebar,
                AnchorTarget::Element(element),
            ))
            .child(btn)
    };

    let (reload_role, reload_label, reload_cmd) = if nav.is_loading {
        (IconRole::Stop, t!("navigation-stop"), NavCommand::Stop)
    } else {
        (
            IconRole::Reload,
            t!("navigation-reload"),
            NavCommand::Reload,
        )
    };

    let probe = if single_sidebar {
        sidebar_control_probe(Rc::clone(collector))
    } else {
        toolbar_control_probe(Rc::clone(collector))
    };
    div()
        .relative()
        .flex_none()
        .flex()
        .items_center()
        .child(probe)
        .child(nav_btn(
            "nav-back",
            IconRole::Back,
            IconArtwork::SelectedPack,
            t!("navigation-back"),
            nav.can_go_back,
            NavCommand::Back,
            Element::Back,
        ))
        .child(nav_btn(
            "nav-forward",
            IconRole::Forward,
            IconArtwork::SelectedPack,
            t!("navigation-forward"),
            nav.can_go_forward,
            NavCommand::Forward,
            Element::Forward,
        ))
        .child(nav_btn(
            "nav-reload",
            reload_role,
            IconArtwork::FixedFluent,
            reload_label,
            true,
            reload_cmd,
            Element::Reload,
        ))
        .into_any_element()
}

/// Renders the compact/sidebar toggle button (`chrome_header.cpp:227-235, 1131-1144`).
pub(crate) fn render_sidebar_toggle(
    session: &WeakEntity<ShellSession>,
    layout: &ShellLayout,
    colors: ToolbarColors,
    theme: &Theme,
    probe: Option<AnyElement>,
) -> AnyElement {
    let sidebar_hidden = layout.vertical_top_toolbar()
        && layout.sidebar_visibility_overridden
        && !layout.sidebar_visible;
    let label = if sidebar_hidden {
        t!("sidebar-toggle-sidebar")
    } else {
        t!("layout-compact-mode")
    };
    let session = session.clone();
    let btn = IconButton::new(
        "header-sidebar-toggle",
        Icon::Role(IconRole::Sidebar),
        label,
    )
    .tab_stop()
    .size(theme.spacing.button_size)
    .icon_size(theme.spacing.icon_size)
    .color(colors.icon)
    .surface(colors.surface)
    .enabled(!layout.sidebar_creating_space)
    .on_click(move |event, _, cx| {
        let slides = matches!(event, ClickEvent::Mouse(_));
        let origin = crate::session::commands::click_origin(event.modifiers());
        drop(session.update(cx, |session, cx| {
            if slides {
                session.note_sidebar_click();
            }
            session.dispatch(
                kr_core::command::UiCommand::Layout(
                    kr_core::command::layout::LayoutAction::ToggleSidebar(SidebarToggle::Compact),
                ),
                origin,
                cx,
            );
        }));
    });
    div()
        .flex_none()
        .mx(theme.spacing.button_margin)
        .child(
            div()
                .relative()
                .size(theme.spacing.button_size)
                .children(probe)
                .child(btn),
        )
        .into_any_element()
}

/// Renders the browser application menu button (`chrome_header.cpp:252-260`).
pub(crate) fn render_app_menu_button(
    session: &WeakEntity<ShellSession>,
    collector: &Rc<RefCell<CaptionControlsCollector>>,
    single_sidebar: bool,
    colors: ToolbarColors,
    theme: &Theme,
) -> AnyElement {
    let session = session.clone();
    let btn = IconButton::new(
        "header-app-menu",
        Icon::Role(IconRole::More),
        t!("menu-app-menu"),
    )
    .tab_stop()
    .artwork(IconArtwork::FixedFluent)
    .size(theme.spacing.button_size)
    .icon_size(theme.spacing.icon_size)
    .color(colors.icon)
    .surface(colors.surface)
    .on_click(move |event, _, cx| {
        if let Some(session_entity) = session.upgrade() {
            let full_context = event.modifiers().shift;
            cx.defer(move |cx| {
                session_entity.update(cx, |s, cx| {
                    let anchor = s.element_anchor(Element::AppMenu);
                    let _ = s.request_menu(MenuKind::App, 0, anchor, full_context, cx);
                });
            });
        }
    });
    div()
        .flex_none()
        .mx(theme.spacing.button_margin)
        .child(
            div()
                .relative()
                .size(theme.spacing.button_size)
                .child(app_menu_anchor_probe(Rc::clone(collector), single_sidebar))
                .child(btn),
        )
        .into_any_element()
}

/// Computes the address field height for the current row height
/// (`chrome_header.cpp:581-593`).
#[must_use]
pub(crate) fn address_field_height(layout: &ShellLayout, theme: &Theme) -> Pixels {
    let row_h = if layout.chrome_row_height > 0.0 {
        layout.chrome_row_height
    } else if layout.toolbar_layout == ToolbarLayout::Single {
        f32::from(theme.spacing.single_header_height)
    } else {
        f32::from(theme.spacing.header_height)
    };
    let btn: f32 = theme.spacing.button_size.into();
    let margin: f32 = theme.spacing.button_margin.into();
    px(btn.min((row_h - 2.0 * margin).max(0.0)))
}

/// Builds the inline [`AddressPill`] using a retained [`FadeTextCache`] for
/// the shaped URL, whose tail fades where the field clips it.
#[expect(
    clippy::too_many_arguments,
    reason = "Header address pill combines browser intent handle, layout, nav state, palette, width, and retained cache"
)]
pub(crate) fn build_address_pill(
    browser: &Rc<dyn Browser>,
    layout: &ShellLayout,
    nav: &NavState,
    colors: ToolbarColors,
    available_width: f32,
    fade_cache: &mut FadeTextCache,
    session_weak: &WeakEntity<ShellSession>,
    session: Option<&ShellSession>,
    collector: &Rc<RefCell<CaptionControlsCollector>>,
    window: &Window,
    theme: &Theme,
) -> AddressPill {
    let single = layout.toolbar_layout == ToolbarLayout::Single;
    let presented = session.map(|s| {
        let store = s.store();
        let prefs = store.window().prefs().flags;
        present_address(
            store.navigation(),
            store.command_bar(),
            layout,
            prefs,
            s.toolbar_actions().rows(),
        )
    });
    let (raw_text, is_placeholder, security, show_security) = if let Some(display) = presented {
        let (raw, placeholder) = match display.text {
            AddressDisplayText::Browser(text) => (SharedString::from(text.to_owned()), false),
            AddressDisplayText::Placeholder(_) => (t!("address-address"), true),
        };
        (
            raw,
            placeholder,
            display.security.level,
            display.security.visible,
        )
    } else {
        let is_placeholder = nav.display_text.is_empty();
        let raw = if is_placeholder {
            t!("address-address")
        } else {
            SharedString::from(nav.display_text.clone())
        };
        (raw, is_placeholder, nav.security, true)
    };
    let progress_entity: Option<Entity<AddressProgressState>> = session
        .filter(|_| !single || !layout.sidebar_creating_space)
        .map(ShellSession::address_progress_entity);
    let field_height = address_field_height(layout, theme);

    let actions = session.map_or_else(Vec::new, |session| {
        // The header above has no room for it.
        let here = single && !chat_button::fits_sidebar(single_header_room(layout, theme), theme);
        let chat = here
            .then(|| chat_button::chat_button(session, session_weak, colors, theme, None))
            .flatten();
        let taken = if chat.is_some() {
            chat_button::extent(theme)
        } else {
            0.0
        };
        let (mut actions, _) = ActionStrip::new(session, session_weak, collector, colors, single)
            .page((available_width - taken).max(0.0), window, theme);
        actions.extend(chat);
        actions
    });
    let font = Font {
        family: theme.typography.family.clone(),
        weight: FontWeight::MEDIUM,
        ..Font::default()
    };
    let display_line = fade_cache.shape(
        &raw_text,
        theme.scale_font(theme.typography.size),
        &font,
        window,
    );

    let browser_addr = Rc::clone(browser);
    let session_sec = session_weak.clone();
    let edit_session = session_weak.clone();
    let browser_edit = Rc::clone(browser);
    AddressPill::new(
        raw_text,
        display_line,
        is_placeholder,
        security,
        field_height,
        AddressPillColors {
            fill: colors.field,
            text: colors.text,
            muted: colors.muted,
            icon: colors.icon,
            surface: colors.surface,
        },
    )
    .show_security(show_security)
    .single_sidebar(single)
    .actions(actions)
    .security_probe(security_anchor_probe(Rc::clone(collector), single))
    .when_some(progress_entity, AddressPill::progress)
    .on_activate(move |_, _, cx| {
        let browser = Rc::clone(&browser_addr);
        cx.defer(move |cx| browser.request_address(cx));
    })
    .on_edit(move |event, _, cx| {
        if let Some(session) = edit_session.upgrade() {
            let position = session
                .read(cx)
                .surface_point_to_frame(single, event.position);
            let browser = Rc::clone(&browser_edit);
            cx.defer(move |cx| browser.request_address_edit_menu(position, cx));
        }
    })
    .on_security(move |event, _, cx| {
        if let Some(session_entity) = session_sec.upgrade() {
            let full_context = event.modifiers().shift;
            cx.defer(move |cx| {
                session_entity.update(cx, |s, cx| {
                    let anchor = s.element_anchor(Element::SecurityChip);
                    let _ = s.request_menu(MenuKind::Security, 0, anchor, full_context, cx);
                });
            });
        }
    })
}

/// Room beside the window buttons, if they're in the row of the single sidebar's
/// buttons.
fn beside_captions(layout: &ShellLayout, theme: &Theme) -> Pixels {
    if layout.captions.home == CaptionHome::Sidebar && layout.sidebar_caption_row <= 0.0 {
        let padding = f32::from(theme.spacing.sidebar_padding);
        px((layout.system_look.metrics().caption_inset() - padding).max(0.0))
    } else {
        px(0.0)
    }
}

/// What the single sidebar's buttons can share.
fn single_header_room(layout: &ShellLayout, theme: &Theme) -> f32 {
    layout.sidebar.width
        - f32::from(2.0 * theme.spacing.sidebar_padding + beside_captions(layout, theme))
}

/// Renders the two single-sidebar header rows (`sidebar_top` + `address_row`)
/// mounted at the top of `SidebarChrome` when `ToolbarLayout::Single`
/// (`chrome_header.cpp:358-429`, `sidebar_chrome.cpp:106-108`).
#[expect(
    clippy::too_many_arguments,
    reason = "Single-sidebar header forwards browser handle, session handle, layout, nav state, ellipsis cache, and collector"
)]
pub(crate) fn render_single_sidebar_header(
    browser: &Rc<dyn Browser>,
    session: &WeakEntity<ShellSession>,
    layout: &ShellLayout,
    nav: &NavState,
    fade_cache: &mut FadeTextCache,
    collector: &Rc<RefCell<CaptionControlsCollector>>,
    address_opacity: Option<f32>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let session_entity = session.upgrade();
    let ink = session_entity.as_ref().map_or(theme.chrome_ink, |session| {
        session.read(cx).control_ink(cx).0
    });
    let colors = ToolbarColors::resolve(theme, None, false).blend_ink(ink);
    let row_h = if layout.chrome_row_height > 0.0 {
        px(layout.chrome_row_height)
    } else {
        theme.spacing.single_header_height
    };
    let margin_y = theme.spacing.sidebar_padding / 2.0;
    let sidebar_pad: f32 = theme.spacing.sidebar_padding.into();
    let avail_w = (layout.sidebar.width - 2.0 * sidebar_pad).max(0.0);

    let pill = address_opacity.map(|opacity| {
        let pill = build_address_pill(
            browser,
            layout,
            nav,
            colors,
            avail_w,
            fade_cache,
            session,
            session_entity.as_ref().map(|s| s.read(cx)),
            collector,
            window,
            theme,
        )
        .caption_probe(address_anchor_probe(Rc::clone(collector), true));
        let row = div()
            .relative()
            .flex_none()
            .h(row_h)
            .w_full()
            .flex()
            .items_center()
            .opacity(opacity)
            .child(pill);
        if layout.sidebar_creating_space {
            row.child(div().absolute().inset_0().occlude())
        } else {
            row
        }
    });

    // Room for the window buttons, in this row or in one above it.
    let in_sidebar = layout.captions.home == CaptionHome::Sidebar;
    let caption_row = px(layout.sidebar_caption_row);
    let beside_captions = beside_captions(layout, theme);
    let chat = session_entity
        .as_ref()
        .filter(|_| chat_button::fits_sidebar(single_header_room(layout, theme), theme))
        .and_then(|entity| {
            let probe = sidebar_control_probe(Rc::clone(collector));
            chat_button::chat_button(entity.read(cx), session, colors, theme, Some(probe))
        });
    let leading_captions = layout.captions.set.leading;

    let toolbar_actions = session_entity.as_ref().map_or_else(Vec::new, |entity| {
        ActionStrip::new(entity.read(cx), session, collector, colors, true)
            .toolbar(avail_w, 0.0, theme)
            .0
    });

    div()
        .flex_none()
        .w_full()
        .flex()
        .flex_col()
        .when(caption_row > px(0.0), |el| {
            el.child(div().flex_none().h(caption_row))
        })
        .child(
            div()
                .flex_none()
                .h(row_h)
                .w_full()
                .when(in_sidebar && leading_captions, |el| el.pl(beside_captions))
                .when(in_sidebar && !leading_captions, |el| el.pr(beside_captions))
                .my(margin_y)
                .pb(theme.spacing.separator_thickness)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .child(render_app_menu_button(
                            session, collector, true, colors, theme,
                        ))
                        .child(render_sidebar_toggle(
                            session,
                            layout,
                            colors,
                            theme,
                            Some(sidebar_control_probe(Rc::clone(collector))),
                        ))
                        .children(chat),
                )
                .child(render_navigation_buttons(
                    session, nav, colors, theme, collector, true,
                )),
        )
        .children(pill)
        .when(!toolbar_actions.is_empty(), |el| {
            el.child(
                div()
                    .flex_none()
                    .w_full()
                    .flex()
                    .items_center()
                    .children(toolbar_actions),
            )
        })
        .into_any_element()
}

/// Computes the inline tab-strip slot width in Compact top-bar mode
/// (`chrome_header.cpp:122-125, 599-601, 1017-1030`): everything left in
/// `layout.navigation` after the leading navigation cluster, the fixed
/// `compact_address_width` column, and the trailing Library + App menu group,
/// with the chat's button where the window has one.
#[must_use]
pub(crate) fn compact_tab_strip_width(layout: &ShellLayout, chat: bool, theme: &Theme) -> f32 {
    let btn_extent =
        f32::from(theme.spacing.button_size) + 2.0 * f32::from(theme.spacing.button_margin);
    let leading_w = 3.0 * btn_extent;
    let trailing_w = if chat { 3.0 } else { 2.0 } * btn_extent;
    let nav_w = layout.navigation.width.max(0.0);
    let address_w =
        toolbar_address_width(layout, nav_w, leading_w, trailing_w, theme).unwrap_or(0.0);
    (nav_w - leading_w - trailing_w - address_w).max(0.0)
}

/// Computes the address container width inside the top toolbar row for Compact
/// and Centered-Address modes (`chrome_header.cpp:1016-1057`).
#[must_use]
pub(crate) fn toolbar_address_width(
    layout: &ShellLayout,
    toolbar_width: f32,
    leading_width: f32,
    trailing_width: f32,
    theme: &Theme,
) -> Option<f32> {
    let btn: f32 = theme.spacing.button_size.into();
    let field_pad: f32 = theme.spacing.field_padding.into();
    let min_address = 2.0 * (btn + field_pad);
    if layout.tabs == TabLayout::Compact {
        let tab_pad: f32 = theme.spacing.tab_padding.into();
        let icon: f32 = theme.spacing.icon_size.into();
        let gap: f32 = theme.spacing.tab_icon_gap.into();
        let close: f32 = theme.spacing.close_button_size.into();
        let min_tabs = tab_pad + icon + gap + close + btn;
        let avail = (toolbar_width - leading_width - trailing_width).max(0.0);
        return Some(compact_address_width(avail, min_address, min_tabs));
    }
    if layout.centered_address {
        let url_margin: f32 = theme.spacing.urlbar_margin.into();
        let slot_w = (toolbar_width - leading_width - trailing_width - 2.0 * url_margin).max(0.0);
        let slot = kr_core::core::geometry::Rect {
            x: leading_width + url_margin,
            y: 0.0,
            width: slot_w,
            height: f32::from(address_field_height(layout, theme)),
        };
        let centered = centered_address_bounds(slot, toolbar_width, min_address);
        return Some(centered.width);
    }
    None
}
